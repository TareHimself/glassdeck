#!/bin/sh
# Checks the launcher's take_over() on Linux (or WSL: wsl -d Ubuntu -- sh device/test-launcher-take-over.sh).
# Its real function runs in a stand-in launcher whose loop keeps a fake receiver (a copy of sleep named
# glassdeck-receiver) running, beside a background subshell like confirm_when_up. A first launcher must
# take over from nothing; a second must stop the first, all its subshells and its receiver. Then
# usb_prepare_retrying() runs with a stand-in setup that fails.
set -u
LAUNCH_SRC=$(dirname "$0")/packages/glassdeck-bootstrap/data/usr/lib/glassdeck/glassdeck-launch.sh
T=$(mktemp -d)
cp /bin/sleep "$T/glassdeck-receiver"
PATH="$T:$PATH"
export PATH

{
    echo '#!/bin/sh'
    echo "LAUNCHERS=$T/launchers; STARTED_WITH=$T/started-with; TAKE_OVER_WAIT_S=3; RESTART_DELAY_S=1; SELF=$T/glassdeck-launch.sh; LOG=$T/log"
    echo 'log() { echo "$$: $*" >> "$LOG"; }'
    echo 'usb_down() { log "usb_down"; }'
    sed -n '/^take_over() {$/,/^}$/p' "$LAUNCH_SRC"
    echo 'take_over'
    echo '( while true; do sleep 1; done ) &'
    echo 'while true; do glassdeck-receiver 1000 & wait $!; done'
} > "$T/glassdeck-launch.sh"
chmod +x "$T/glassdeck-launch.sh"
grep -q "pgrep -f" "$T/glassdeck-launch.sh" || { echo "FAIL: no take_over() in $LAUNCH_SRC"; exit 1; }

fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
stop_all() {
    pkill -f "$T/glassdeck-launch.sh"
    kill $(pidof glassdeck-receiver) 2>/dev/null
}

setsid "$T/glassdeck-launch.sh" </dev/null >/dev/null 2>&1 &
sleep 1
first_receiver=$(pidof glassdeck-receiver)
first=$(pgrep -f "$T/glassdeck-launch.sh" | tr '\n' ' ')
check "the first launcher started one receiver" '[ -n "$first_receiver" ] && [ "$(echo $first_receiver | wc -w)" -eq 1 ]'
check "the first launcher took over from nothing" '! grep -q "taking over" "$T/log" 2>/dev/null'

echo older > "$T/started-with"
setsid "$T/glassdeck-launch.sh" </dev/null >/dev/null 2>&1 &
sleep 3
second_receiver=$(pidof glassdeck-receiver)
left=0
for pid in $first; do kill -0 "$pid" 2>/dev/null && left=1; done
check "the second launcher said it took over" 'grep -q "taking over from the launcher that was running" "$T/log"'
check "every process of the first launcher is gone" '[ "$left" -eq 0 ]'
check "the first receiver is gone, and one new one runs" '[ -n "$second_receiver" ] && [ "$second_receiver" != "$first_receiver" ] && [ "$(echo $second_receiver | wc -w)" -eq 1 ]'
check "the USB function was taken out" 'grep -q usb_down "$T/log"'
check "started-with was cleared, for the new receiver to write" '[ ! -e "$T/started-with" ]'

stop_all

# usb_prepare_retrying(): a setup that fails twice works on the third try, with the function taken out
# after each failure; one that always fails stops after USB_TRIES.
{
    echo "USB_TRIES=3; RESTART_DELAY_S=0; LOG=$T/retry-log"
    echo 'usb_down() { echo down >> "$LOG"; }'
    echo 'usb_prepare() { echo try >> "$LOG"; [ "$(grep -c try "$LOG")" -ge "$WORKS_ON" ]; }'
    sed -n '/^usb_prepare_retrying() {$/,/^}$/p' "$LAUNCH_SRC"
    echo 'usb_prepare_retrying'
} > "$T/retry.sh"
grep -q "until usb_prepare" "$T/retry.sh" || { echo "FAIL: no usb_prepare_retrying() in $LAUNCH_SRC"; exit 1; }
rm -f "$T/retry-log"
WORKS_ON=3 sh "$T/retry.sh"
check "a setup that fails twice works on the third try" '[ $? -eq 0 ] && [ "$(tr "\n" " " < "$T/retry-log")" = "try down try down try " ]'
rm -f "$T/retry-log"
WORKS_ON=9 sh "$T/retry.sh"
check "one that always fails gives up after 3 tries" '[ $? -ne 0 ] && [ "$(grep -c try "$T/retry-log")" -eq 3 ]'

rm -rf "$T"
exit "$fail"
