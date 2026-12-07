#!/system/bin/sh
# 15 秒后把本次启动的日志写到 persist，70 秒后重启回系统。
sleep 25
{
  echo "=== date ==="; date
  echo "=== console-ramoops-0 ==="; cat /sys/fs/pstore/console-ramoops-0 2>/dev/null
  echo "=== dmesg ==="; dmesg 2>/dev/null
  echo "=== input devices ==="; cat /proc/bus/input/devices 2>/dev/null
  echo "=== recovery.log ==="; cat /skyward/run/recovery.log 2>/dev/null
  echo "=== ps ==="; ps -A 2>/dev/null
  echo "=== usb ==="; for p in sys.usb.config sys.usb.state sys.usb.ffs.ready sys.usb.controller sys.usb.configfs; do echo "$p=$(getprop $p)"; done
  echo "=== leds ==="; ls /sys/class/leds 2>/dev/null; cat /sys/class/leds/lcd-backlight/brightness 2>/dev/null
} > /mnt/vendor/persist/skyward-diag.txt 2>&1
sync
sleep 55
reboot
