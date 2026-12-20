#!/bin/sh
# Started at boot in place of the stock launcher (see /usr/bin/flux-weston-autolaunch.sh), and by an
# install while an older launcher runs, which it takes over from. Starts the stock bridge exactly as
# stock does, so USB uploads keep working, then runs our receiver on KMS instead of Weston and the
# stock UI. Anything it can't do falls back to the stock launcher.

# An install starts it in /home/root, where mount would take FunctionFS's name, glassdeck, for the
# folder of that name.
cd /
GLASSDECK=/home/root/glassdeck
RESCUE=$GLASSDECK/rescue/flux-weston-autolaunch.sh
ARMED=$GLASSDECK/armed
# There from an install until the PC has reached the build it installed
UNPROVEN=$GLASSDECK/unproven
# The receiver makes it when the PC opens the Link over USB; restarting the keyboard clears /run.
PC_CONNECTED=/run/glassdeck-pc-connected
LOG=$GLASSDECK/launch.log
CRASH_LOG=$GLASSDECK/crash.log
BIN=/usr/lib/glassdeck
SELF=$BIN/glassdeck-launch.sh
# Launchers running when this one starts: only one from before an install, at that point
LAUNCHERS=/tmp/glassdeck-launchers
# Which startup scripts the running launcher came with; the first receiver it starts writes it.
STARTED_WITH=/run/glassdeck-started-with
TAKE_OVER_WAIT_S=10
# A receiver that stays up this long counts as a good boot.
CONFIRM_AFTER_S=60
RESTART_DELAY_S=2
# A receiver that keeps stopping early waits longer each time, up to this. Garfield has USB to itself
# while it waits, which is when the PC can roll an update back.
MAX_RESTART_DELAY_S=60
LOG_LINES_KEPT=2000
LOG_TRIM_EVERY_S=600
# Without its USB function the receiver has no PC to talk to, and the network must not reach it.
LOOPBACK_ONLY=127.0.0.1:7878

mkdir -p "$GLASSDECK"
log() {
    echo "$(date '+%Y-%m-%d %H:%M:%S') $*" >> "$LOG"
}

# Cuts a log to its last lines in place, so a program still appending to it carries on in the same file.
# With no room for the copy the disk is full, and an empty log is what frees it.
trim_log() {
    [ -f "$1" ] || return 0
    if tail -n "$LOG_LINES_KEPT" "$1" > "$1.tmp"; then
        cat "$1.tmp" > "$1"
    else
        : > "$1"
    fi
    rm -f "$1.tmp"
}
trim_logs() {
    trim_log "$LOG"
    trim_log "$GLASSDECK/receiver.log"
    trim_log "$GLASSDECK/stock-bridge.log"
}
trim_logs

run_stock() {
    log "running the stock launcher: $1"
    pgrep -x weston >/dev/null 2>&1 || /etc/init.d/S49weston start >> "$LOG" 2>&1
    exec "$RESCUE"
}

[ -x "$RESCUE" ] || { log "no rescue copy of the stock launcher; nothing to fall back to"; exit 1; }
[ -x "$BIN/glassdeck-receiver" ] || run_stock "the receiver isn't installed"

# Runs Flux's own launcher without its last line, which starts garfunkel (the stock UI) in the
# foreground. Everything before it stays stock: the GPU clock cap, NTP, the IPK monitor and
# garfield, each under its own watchdog in the background. A launcher that doesn't look like
# the one we know (v1.0.13) isn't run this way.
STOCK_BRIDGE=/tmp/glassdeck-stock-bridge.sh
GARFIELD_WAIT_S=30
start_stock_bridge() {
    pgrep -f "$STOCK_BRIDGE" >/dev/null 2>&1 && { log "the stock bridge is already running"; return 0; }
    grep -qx 'start_garfield_with_watchdog &' "$RESCUE" || { log "the stock launcher doesn't start garfield the way we know"; return 1; }
    grep -qx 'start_garfunkel_with_watchdog' "$RESCUE" || { log "the stock launcher doesn't end with garfunkel the way we know"; return 1; }
    grep -vx 'start_garfunkel_with_watchdog' "$RESCUE" > "$STOCK_BRIDGE" || return 1
    bash "$STOCK_BRIDGE" >> "$GLASSDECK/stock-bridge.log" 2>&1 &
    waited=0
    until pgrep -f "garfield /dev/ffs-garfield" >/dev/null 2>&1; do
        [ "$waited" -ge "$GARFIELD_WAIT_S" ] && { log "garfield didn't start within ${GARFIELD_WAIT_S}s"; return 1; }
        sleep 1
        waited=$((waited + 1))
    done
    log "garfield is running under the stock watchdog"
}

# Weston (started by init before this launcher) holds the display; the receiver needs KMS.
stop_weston() {
    /etc/init.d/S49weston stop >> "$LOG" 2>&1
    waited=0
    while pgrep -x weston >/dev/null 2>&1; do
        [ "$waited" -ge 10 ] && { log "weston didn't stop"; return 1; }
        sleep 1
        waited=$((waited + 1))
    done
}

# The panel is mounted the way Flux's Weston config says; the receiver turns it the same way.
WESTON_INI=/etc/xdg/weston/weston.ini
# What each key does, as Flux keeps it (Polymath edits it); the labels follow it.
FLUX_KEYMAP=/home/root/flux/config/keymap.json
# The key scanner's serial link; garfunkel read it, and with garfunkel not started the receiver does.
SCANNER_UART=/dev/ttyS3
panel_rotation() {
    transform=$(sed -n 's/^[[:space:]]*transform=[[:space:]]*//p' "$WESTON_INI" 2>/dev/null | head -1)
    case "$transform" in
        "" | normal) echo 0 ;;
        rotate-180) echo 180 ;;
        *) return 1 ;;
    esac
}
ROTATION=$(panel_rotation) || run_stock "the panel is mounted in a way the receiver can't turn ($WESTON_INI)"

start_stock_bridge || run_stock "garfield couldn't be started the stock way"
stop_weston || run_stock "weston kept the display"

# The receiver's packages and state need storage that survives a reboot.
state_root() {
    fstype=$(df -T /var/lib 2>/dev/null | awk 'NR==2{print $2}')
    probe=/var/lib/.glassdeck-write-test
    if [ "$fstype" != tmpfs ] && touch "$probe" 2>/dev/null; then
        rm -f "$probe"
        echo /var/lib/glassdeck
    else
        echo "$GLASSDECK"
    fi
}
ROOT=$(state_root)
mkdir -p "$ROOT/packages" "$ROOT/state"
log "receiver keeps packages and state in $ROOT"

# A build that was just installed can stay up with USB that doesn't work, and the PC couldn't reach it to
# put another one in. So its first good boot also needs the PC to have connected.
boot_is_good() {
    [ ! -e "$UNPROVEN" ] || [ -e "$PC_CONNECTED" ]
}

# The boot counter (S04glassdeck-guard) falls back to stock after two boots that aren't confirmed. One
# receiver process that stays up this long confirms this one; one that keeps restarting never does.
confirm_when_up() {
    up=0
    last=
    while [ "$up" -lt "$CONFIRM_AFTER_S" ]; do
        sleep 1
        running=$(pidof glassdeck-receiver)
        if [ -n "$running" ] && [ "$running" = "$last" ]; then
            up=$((up + 1))
        else
            up=0
        fi
        last=$running
    done
    boot_is_good || log "the receiver has been up ${CONFIRM_AFTER_S}s; this build is new, so it's confirmed once the PC connects"
    until boot_is_good; do
        sleep 1
    done
    if [ -f "$ARMED" ]; then
        echo 0 > "$ARMED"
        rm -f "$UNPROVEN"
        sync
        log "confirmed: the receiver has been up ${CONFIRM_AFTER_S}s"
    fi
}

# The receiver's own USB function, added beside garfield's in garfield's gadget only while the
# receiver runs. Garfield's function is never touched; while ours is in, the device is composite and
# gets its own bcdDevice, so Windows reads the descriptors that pick WinUSB again.
GADGET=/sys/kernel/config/usb_gadget/g1
FUNCTION=$GADGET/functions/ffs.glassdeck
LINK=$GADGET/configs/c.1/ffs.glassdeck
FFS=/dev/ffs-glassdeck
COMPOSITE_BCD=0x4744
SAVED_BCD=/tmp/glassdeck-usb-bcd
SAVED_UDC=/tmp/glassdeck-usb-udc
EP1_WAIT_S=10

usb_udc() {
    if [ -s "$SAVED_UDC" ]; then cat "$SAVED_UDC"; else ls /sys/class/udc | head -1; fi
}

# Unbinds the controller and adds our function; the receiver then writes its descriptors.
usb_prepare() {
    [ -d "$GADGET" ] || { log "no USB gadget at $GADGET"; return 1; }
    udc=$(cat "$GADGET/UDC" 2>/dev/null)
    [ -n "$udc" ] || { log "garfield's USB gadget isn't bound"; return 1; }
    echo "$udc" > "$SAVED_UDC"
    cat "$GADGET/bcdDevice" > "$SAVED_BCD" || { log "couldn't read the gadget's bcdDevice"; return 1; }
    echo "" > "$GADGET/UDC" || { log "couldn't unbind the USB controller"; return 1; }
    echo "$COMPOSITE_BCD" > "$GADGET/bcdDevice" || { log "couldn't set the gadget's bcdDevice"; return 1; }
    mkdir -p "$FUNCTION" || { log "couldn't make $FUNCTION"; return 1; }
    [ -e "$LINK" ] || ln -s "$FUNCTION" "$LINK" || { log "couldn't add $FUNCTION to the configuration"; return 1; }
    mkdir -p "$FFS" || { log "couldn't make $FFS"; return 1; }
    mountpoint -q "$FFS" || mount -t functionfs glassdeck "$FFS" 2>> "$LOG" || { log "couldn't mount FunctionFS at $FFS"; return 1; }
}

# FunctionFS makes ep1 once the receiver's descriptors are in; the controller binds only then.
usb_bind_when_ready() {
    waited=0
    until [ -e "$FFS/ep1" ]; do
        kill -0 "$receiver" 2>/dev/null || { log "the receiver stopped before it set up its USB function"; return 1; }
        [ "$waited" -ge "$EP1_WAIT_S" ] && { log "the receiver didn't set up its USB function within ${EP1_WAIT_S}s"; return 1; }
        sleep 1
        waited=$((waited + 1))
    done
    usb_udc > "$GADGET/UDC"
}

# Takes our function out and binds garfield's gadget as it was. Safe to run at any stage.
usb_down() {
    echo "" > "$GADGET/UDC" 2>/dev/null
    rm -f "$LINK"
    umount -l "$FFS" 2>/dev/null
    rmdir "$FUNCTION" 2>/dev/null
    [ -s "$SAVED_BCD" ] && cat "$SAVED_BCD" > "$GADGET/bcdDevice"
    usb_udc > "$GADGET/UDC" || log "couldn't bind the USB controller again"
}

run_receiver() {
    "$BIN/glassdeck-receiver" --panel-rotation "$ROTATION" --keymap "$FLUX_KEYMAP" --scanner-uart "$SCANNER_UART" --packages "$ROOT/packages/" --state "$ROOT/state/" "$@" >> "$GLASSDECK/receiver.log" 2>&1
}

# What the receiver and the kernel last said, before receiver.log is cut or a reboot clears the kernel's.
log_crash() {
    {
        echo "===== The receiver stopped with $1"
        echo "at: $(date '+%Y-%m-%d %H:%M:%S')"
        echo "--- its last messages"
        tail -n 60 "$GLASSDECK/receiver.log"
        echo "--- the kernel's last messages"
        dmesg | tail -n 40
        echo
    } >> "$CRASH_LOG" 2>&1
    tail -n 2000 "$CRASH_LOG" > "$CRASH_LOG.tmp" && mv -f "$CRASH_LOG.tmp" "$CRASH_LOG"
    sync
}

# The receiver, and its renderers, which hold the display until they've gone and outlive it for a
# moment: a new receiver started before then can't use the display.
stop_receiver() {
    kill $(pidof glassdeck-receiver glassdeck-gpu) 2>/dev/null
    waited=0
    while pidof glassdeck-receiver glassdeck-gpu >/dev/null 2>&1; do
        if [ "$waited" -ge "$TAKE_OVER_WAIT_S" ]; then
            log "the receiver or its renderers didn't stop within ${TAKE_OVER_WAIT_S}s; killing them"
            kill -9 $(pidof glassdeck-receiver glassdeck-gpu) 2>/dev/null
            break
        fi
        sleep 1
        waited=$((waited + 1))
    done
}

# After an install, the launcher that was running stops with its receiver, and this one carries on
# from what it set up (the stock bridge, Weston stopped), so a changed launcher needs no replug. pgrep
# writes to a file, as a subshell of this launcher would match too.
take_over() {
    pgrep -f "$SELF" > "$LAUNCHERS"
    older=$(grep -vx "$$" "$LAUNCHERS")
    [ -n "$older" ] || return 0
    log "taking over from the launcher that was running"
    kill $older 2>/dev/null
    stop_receiver
    usb_down
    rm -f "$STARTED_WITH"
}
# What to wait before the next start: longer each time the receiver stops before it counted as up.
next_restart_delay() {
    if [ "$2" -ge "$CONFIRM_AFTER_S" ]; then
        echo "$RESTART_DELAY_S"
    elif [ "$(($1 * 2))" -ge "$MAX_RESTART_DELAY_S" ]; then
        echo "$MAX_RESTART_DELAY_S"
    else
        echo "$(($1 * 2))"
    fi
}

keep_logs_small() {
    while true; do
        sleep "$LOG_TRIM_EVERY_S"
        trim_logs
    done
}

take_over
confirm_when_up &
keep_logs_small &

restart_delay=$RESTART_DELAY_S
while true; do
    started=$(date +%s)
    if usb_prepare; then
        run_receiver --usb-function "$FFS" &
        receiver=$!
        if usb_bind_when_ready; then
            log "USB link up"
        else
            usb_down
        fi
        wait "$receiver"
        status=$?
        usb_down
    else
        log "couldn't add the USB function; running the receiver without it"
        usb_down
        run_receiver --listen "$LOOPBACK_ONLY"
        status=$?
    fi
    restart_delay=$(next_restart_delay "$restart_delay" "$(($(date +%s) - started))")
    log "receiver exited with $status; restarting in ${restart_delay}s"
    [ "$status" -eq 0 ] || log_crash "$status"
    trim_logs
    sleep "$restart_delay"
done
