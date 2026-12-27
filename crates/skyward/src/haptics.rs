use crate::waveform::{made, scaled, share, ticks, RATE, TICKS_RATE};
use anyhow::{anyhow, ensure, Context, Result};
use evdev::raw_stream::RawDevice;
use skyward_config::Strength;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// linux/input-event-codes.h
const EV_FF: u16 = 0x15;
const FF_PERIODIC: u16 = 0x51;
const FF_CUSTOM: u16 = 0x5d;

/// The ticks play at this share of the drive the driver gives samples at in
/// full, whatever the slider says: the 17 Ultra's own system plays them at
/// 3527 mV of the 8500 mV its device tree gives.
const TICKS_STRENGTH: f32 = 0.415;
/// How long the ticks stay loaded once their samples have run out, as the
/// phone's own system leaves them: the motor comes to rest on its own
/// before taking them away brakes it.
const TICKS_REST: Duration = Duration::from_millis(40);

/// The vibration motor. Most phones play it through the kernel's
/// force-feedback events; a phone whose driver offers only an LED plays it,
/// for a time and at an amplitude, through that.
pub struct Haptics {
    motor: Motor,
    strength: Strength,
}

enum Motor {
    /// Played through the kernel's force-feedback events.
    Effects(Effects),
    /// Played through the LED the driver puts the motor under.
    Led(Led),
}

impl Haptics {
    /// The motor the phone has: its force-feedback device where it has one,
    /// or else the LED the configuration names.
    pub fn open(cfg: &skyward_config::Haptics) -> Result<Haptics> {
        let strength = cfg.strength;
        match feedback_device() {
            Ok((path, dev)) => Ok(Haptics { motor: Motor::Effects(Effects::open(path, dev, cfg)?), strength }),
            Err(e) => {
                let Some(dir) = &cfg.led else { return Err(e) };
                let led = Led::open(dir).with_context(|| format!("{e:#}, and no motor at {dir}"))?;
                let _ = skyward_sys::kmsg(&format!("haptics: no force-feedback device; the motor is the LED at {dir}"));
                Ok(Haptics { motor: Motor::Led(led), strength })
            }
        }
    }

    /// One short click at the strength the slider's `position` gives. Gives
    /// how long it plays.
    pub fn click(&mut self, position: f32) -> Result<Duration> {
        let share = share(&self.strength, position);
        match &mut self.motor {
            Motor::Effects(e) => e.start(false, share),
            Motor::Led(l) => l.play(CLICK_MS, share),
        }
    }

    /// The ticks of the screen going off, as strong as the phone's own
    /// system plays them whatever the slider says. Gives how long they play.
    pub fn ticks(&mut self) -> Result<Duration> {
        match &mut self.motor {
            Motor::Effects(e) => e.start(true, TICKS_STRENGTH),
            Motor::Led(l) => l.ticks(),
        }
    }
}

/// What a click is.
enum Click {
    /// A waveform the driver keeps, by its number. The driver says how long
    /// it plays as it loads it.
    Kept(i16),
    /// Samples made at the motor's resonant frequency, which the driver
    /// plays as they are, at `rate` a second.
    Samples { data: Vec<i8>, rate: u32 },
}

/// How long a click plays on a motor driven as an LED.
const CLICK_MS: u32 = 25;
/// Each of the two ticks lasts this long; the second starts where the
/// phone's own system starts it, 55 ms in.
const TICK_MS: u32 = 12;
const TICK_APART: Duration = Duration::from_millis(55);
/// The second tick plays this share of the first.
const SECOND_TICK: f32 = 0.79;

/// The motor played through the LED class its driver puts it under: the
/// driver plays it for `duration` milliseconds at `brightness` of
/// `max_brightness`, started with `activate`, and stops it when the time is
/// up. A driver that gives the motor a `gain` takes the strength there too,
/// `brightness` alone being no amplitude on this one. Its samples cannot be
/// given, only the strength and the time, which is all a click and the
/// ticks need.
struct Led {
    dir: PathBuf,
    top: u32,
    gain: bool,
}

impl Led {
    fn open(dir: &str) -> Result<Led> {
        let dir = PathBuf::from(dir);
        let top: u32 = fs::read_to_string(dir.join("max_brightness"))
            .with_context(|| format!("read {}/max_brightness", dir.display()))?
            .trim()
            .parse()
            .with_context(|| format!("parse {}/max_brightness", dir.display()))?;
        ensure!(top > 0, "{} says the motor never lights", dir.display());
        for name in ["brightness", "duration", "activate"] {
            ensure!(dir.join(name).exists(), "{} holds no {name}", dir.display());
        }
        let gain = dir.join("gain").exists();
        Ok(Led { dir, top, gain })
    }

    fn play(&self, ms: u32, share: f32) -> Result<Duration> {
        let level = (share.clamp(0.0, 1.0) * self.top as f32).round().max(1.0) as u32;
        self.write("duration", ms)?;
        self.write("brightness", level)?;
        // The driver starts the motor when told to; where a driver starts it
        // as the brightness goes in, this only keeps it playing.
        self.write("activate", 1)?;
        if self.gain {
            // The gain reads back as 0x80 and takes a hex value with the
            // prefix. Starting the motor puts it back to its default, so it
            // is given while the motor plays.
            let path = self.dir.join("gain");
            if fs::write(&path, format!("0x{level:02x}")).is_err() {
                let _ = skyward_sys::kmsg("haptics: the motor's gain did not take its value");
            }
        }
        Ok(Duration::from_millis(u64::from(ms)))
    }

    fn write(&self, name: &str, value: u32) -> Result<()> {
        let path = self.dir.join(name);
        fs::write(&path, value.to_string()).with_context(|| format!("write {value} to {}", path.display()))
    }

    /// The two ticks of the screen going off, the second lighter.
    fn ticks(&self) -> Result<Duration> {
        let length = self.play(TICK_MS, TICKS_STRENGTH)?;
        let (dir, top, gain) = (self.dir.clone(), self.top, self.gain);
        std::thread::spawn(move || {
            std::thread::sleep(TICK_APART.saturating_sub(length));
            let second = Led { dir, top, gain };
            if let Err(e) = second.play(TICK_MS, TICKS_STRENGTH * SECOND_TICK) {
                let _ = skyward_sys::kmsg(&format!("haptics: the second tick did not play: {e:#}"));
            }
        });
        Ok(TICK_APART + Duration::from_millis(u64::from(TICK_MS)))
    }
}

/// The motor played through the kernel's force-feedback events. The driver
/// fills its queue with a made click's samples as the click is loaded,
/// refilling it for no second play, and keeps the click playing after its
/// samples have run out, even when told to stop, until the click is taken
/// away. So each click is loaded as it is played, at the strength the
/// slider gives, and taken away once it has played out.
struct Effects {
    dev: File,
    click: Click,
    ticks: Click,
    /// Whether the driver is given the strength in the samples it plays.
    scale_samples: bool,
    /// The click playing, by its slot and its count, until it is taken
    /// away; a click taken away early by the next is not taken away again.
    playing: Arc<Mutex<Option<(i16, u64)>>>,
    clicks: u64,
}

impl Effects {
    /// The force-feedback device and the configured click. Loading a click
    /// fills the driver's queue with what it plays, so the click is loaded
    /// only as it is played.
    fn open(path: PathBuf, dev: File, cfg: &skyward_config::Haptics) -> Result<Effects> {
        let hz = resonance(&cfg.resonance)?;
        let click = match cfg.click {
            Some(id) => {
                eprintln!("haptics {}: clicks with waveform {id}, ticks made for a motor swinging at {hz} Hz", path.display());
                Click::Kept(id)
            }
            None => {
                eprintln!("haptics {}: clicks and ticks made for a motor swinging at {hz} Hz", path.display());
                Click::Samples { data: made(hz), rate: RATE }
            }
        };
        let ticks = Click::Samples { data: ticks(hz), rate: TICKS_RATE };
        Ok(Effects {
            dev,
            click,
            ticks,
            scale_samples: cfg.scale_samples,
            playing: Arc::new(Mutex::new(None)),
            clicks: 0,
        })
    }

    /// Play the ticks, or else the click, at `share` of its full strength,
    /// after taking away what still plays.
    fn start(&mut self, ticks: bool, share: f32) -> Result<Duration> {
        let mut playing = self.playing.lock().expect("no thread panics while it holds the click playing");
        if let Some((slot, _)) = playing.take() {
            erase(&self.dev, slot).context("take away the click still playing")?;
        }
        let effect = if ticks { &self.ticks } else { &self.click };
        let loaded = upload(&self.dev, effect, share, self.scale_samples).context("load the click")?;
        play(&mut self.dev, loaded.slot).context("play the click")?;
        self.clicks += 1;
        let this = (loaded.slot, self.clicks);
        *playing = Some(this);
        drop(playing);
        let dev = self.dev.try_clone().context("share the motor")?;
        let length = loaded.length + if ticks { TICKS_REST } else { Duration::ZERO };
        // Timed from now: a thread may wait a while before it first runs.
        let until = Instant::now() + length;
        let playing = self.playing.clone();
        std::thread::spawn(move || {
            std::thread::sleep(until.saturating_duration_since(Instant::now()));
            let mut playing = playing.lock().expect("no thread panics while it holds the click playing");
            if *playing == Some(this) {
                *playing = None;
                if let Err(e) = erase(&dev, this.0) {
                    eprintln!("take away the click: {e}");
                }
            }
        });
        Ok(length)
    }
}


/// Play the configured click once at the slider's `position`, or else the
/// ticks of the screen going off, saying how strongly and for how long, for
/// trying out a motor.
pub fn probe(cfg: &skyward_config::Haptics, position: f32, ticks: bool) -> Result<()> {
    let mut haptics = Haptics::open(cfg)?;
    let (what, strength, length) = if ticks {
        ("ticks", TICKS_STRENGTH, haptics.ticks()?)
    } else {
        ("click", share(&cfg.strength, position), haptics.click(position)?)
    };
    // Once it has played out, what played goes with the device as the
    // command ends.
    std::thread::sleep(length);
    println!("played the {what} at {strength:.3} of the full strength, {} ms long", length.as_millis());
    Ok(())
}

/// The first input device under /dev/input that takes periodic
/// force-feedback effects, opened for writing.
fn feedback_device() -> Result<(PathBuf, File)> {
    for (path, dev) in evdev::raw_stream::enumerate() {
        if takes_periodic(&dev) {
            let file = OpenOptions::new().read(true).write(true).open(&path).with_context(|| format!("open {}", path.display()))?;
            return Ok((path, file));
        }
    }
    Err(anyhow!("no input device takes force-feedback effects"))
}

fn takes_periodic(dev: &RawDevice) -> bool {
    dev.supported_ff().is_some_and(|ff| ff.contains(evdev::FFEffectCode::FF_PERIODIC))
}

/// The motor's resonant frequency in hertz, from the file the driver says
/// it in, in tenths of a hertz.
fn resonance(file: &str) -> Result<f32> {
    let text = fs::read_to_string(file).with_context(|| format!("read {file}"))?;
    let tenths: u32 = text.split_whitespace().next().and_then(|n| n.parse().ok()).with_context(|| format!("{file} holds {text:?}"))?;
    ensure!(tenths > 0, "{file} says the motor swings at 0 Hz");
    Ok(tenths as f32 / 10.0)
}

/// A click as the driver loaded it: the slot the kernel keeps it in, and
/// how long it plays.
struct Loaded {
    slot: i16,
    length: Duration,
}

/// Samples handed to the driver to play as they are, as its
/// `custom_fifo_data` lays them out.
#[repr(C)]
struct Samples {
    /// Unused by the driver.
    index: u32,
    length: u32,
    rate: u32,
    data: *const i8,
}

/// Load `click` at `share` of its full strength as a custom periodic
/// effect in a slot of its own. The driver drives the motor at the click's
/// highest voltage times the magnitude; where it is given the strength in
/// the samples it plays, `scale_samples`, they are made that share of
/// themselves and the magnitude is the full one.
fn upload(dev: &File, click: &Click, share: f32, scale_samples: bool) -> Result<Loaded> {
    let share = share.clamp(0.0, 1.0);
    // Kept until the driver has copied what the effect points to.
    let lighter = match click {
        Click::Samples { data, .. } if scale_samples => Some(scaled(data, share)),
        _ => None,
    };
    // The driver tells the two kinds apart by the length in bytes of what
    // the effect points to, and loads nothing for any other length, though
    // the upload still succeeds. For a waveform it keeps it reads the
    // waveform's number from the first of three values and writes how long
    // it plays into the other two, in whole seconds and then milliseconds.
    let mut kept: [i16; 3] = [0; 3];
    let mut samples = Samples { index: 0, length: 0, rate: RATE, data: std::ptr::null() };
    let (len, data) = match click {
        Click::Kept(id) => {
            kept[0] = *id;
            (std::mem::size_of_val(&kept), kept.as_mut_ptr())
        }
        Click::Samples { data, rate } => {
            samples.length = u32::try_from(data.len())?;
            samples.rate = *rate;
            samples.data = lighter.as_deref().unwrap_or(data).as_ptr();
            (std::mem::size_of::<Samples>(), (&mut samples as *mut Samples).cast::<i16>())
        }
    };
    let periodic = libc::ff_periodic_effect {
        waveform: FF_CUSTOM,
        period: 0,
        magnitude: if lighter.is_some() { i16::MAX } else { (share * f32::from(i16::MAX)).round() as i16 },
        offset: 0,
        phase: 0,
        envelope: libc::ff_envelope { attack_length: 0, attack_level: 0, fade_length: 0, fade_level: 0 },
        custom_len: len as u32,
        custom_data: data,
    };
    let mut effect = libc::ff_effect {
        type_: FF_PERIODIC,
        id: -1,
        direction: 0,
        trigger: libc::ff_trigger { button: 0, interval: 0 },
        replay: libc::ff_replay { length: 0, delay: 0 },
        u: [0; 4],
    };
    // The union holds the periodic effect; it is exactly as large.
    const _: () = assert!(std::mem::size_of::<libc::ff_periodic_effect>() == std::mem::size_of::<[u64; 4]>());
    effect.u = unsafe { std::mem::transmute::<libc::ff_periodic_effect, [u64; 4]>(periodic) };
    // EVIOCSFF: _IOW('E', 0x80, struct ff_effect)
    let size = std::mem::size_of::<libc::ff_effect>() as u32;
    let request = (1u32 << 30) | (size << 16) | (u32::from(b'E') << 8) | 0x80;
    if unsafe { libc::ioctl(dev.as_raw_fd(), request as _, &mut effect) } < 0 {
        return Err(io::Error::last_os_error().into());
    }
    let length = match click {
        Click::Kept(id) => {
            let [_, seconds, millis] = kept;
            let length = Duration::from_secs(u64::try_from(seconds)?) + Duration::from_millis(u64::try_from(millis)?);
            ensure!(!length.is_zero(), "the driver loaded waveform {id} without saying how long it plays");
            length
        }
        // The queue is full before the samples start playing.
        Click::Samples { data, rate } => Duration::from_secs_f64(data.len() as f64 / f64::from(*rate)),
    };
    Ok(Loaded { slot: effect.id, length })
}

/// Start the loaded effect in slot `id`.
fn play(dev: &mut File, id: i16) -> io::Result<()> {
    let event = libc::input_event { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, type_: EV_FF, code: id as u16, value: 1 };
    let bytes = unsafe { std::slice::from_raw_parts((&event as *const libc::input_event).cast::<u8>(), std::mem::size_of::<libc::input_event>()) };
    dev.write_all(bytes)
}

/// Take the effect in slot `id` away, which stops it for good.
fn erase(dev: &File, id: i16) -> io::Result<()> {
    // EVIOCRMFF: _IOW('E', 0x81, int)
    let request = (1u32 << 30) | ((std::mem::size_of::<libc::c_int>() as u32) << 16) | (u32::from(b'E') << 8) | 0x81;
    if unsafe { libc::ioctl(dev.as_raw_fd(), request as _, libc::c_int::from(id)) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
