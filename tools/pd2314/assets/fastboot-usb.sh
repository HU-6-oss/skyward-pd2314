#!/system/bin/sh
# 等 fastbootd 真的把 /dev/usb-ffs/fastboot 打开之后，再把它绑到 UDC 上。
# 原厂 init.rc 没有 fastboot 的绑定规则，而属性一变化就绑又太早（functionfs
# 还没打开，symlink 和 UDC 都会失败）。
G=/config/usb_gadget/g1
while true; do
  if [ "$(getprop sys.usb.config)" = "fastboot" ] && [ "$(getprop sys.usb.state)" != "fastboot" ]; then
    # 给 fastbootd 一点时间打开 functionfs
    sleep 2
    echo 0x4EE0 > $G/idProduct 2>/dev/null
    echo fastboot > $G/configs/b.1/strings/0x409/configuration 2>/dev/null
    ln -sfn $G/functions/ffs.fastboot $G/configs/b.1/f1 2>/dev/null
    udc=$(getprop sys.usb.controller)
    if [ -n "$udc" ]; then
      echo "$udc" > $G/UDC 2>/dev/null
      echo "$udc" > $G/UDC 2>/dev/null
    fi
    if [ -s $G/UDC ] || [ -e $G/UDC ]; then
      setprop sys.usb.state fastboot
    fi
  fi
  sleep 1
done
