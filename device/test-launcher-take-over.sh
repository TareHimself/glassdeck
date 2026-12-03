#!/bin/sh
# Checks the launcher's take_over() on Linux (or WSL: wsl -d Ubuntu -- sh device/test-launcher-take-over.sh).
# Its real functions run in a stand-in launcher whose loop keeps a fake receiver and renderer (copies of
# sleep named glassdeck-receiver and glassdeck-gpu) running, beside a background subshell like
# confirm_when_up. A first launcher must take over from nothing; a second must stop the first, all its
# subshells, its receiver and its renderer.
set -u
LAUNCH_SRC=$(dirname "$0")/packages/glassdeck-bootstrap/data/usr/lib/glassdeck/glassdeck-launch.sh
T=$(mktemp -d)
cp /bin/sleep "$T/glassdeck-receiver"
cp /bin/sleep "$T/glassdeck-gpu"
PATH="$T:$PATH"
export PATH

{
    echo '#!/bin/sh'
    echo "LAUNCHERS=$T/launchers; STARTED_WITH=$T/started-with; TAKE_OVER_WAIT_S=3; SELF=$T/glassdeck-launch.sh; LOG=$T/log"
    echo 'log() { echo "$$: $*" >> "$LOG"; }'
    echo 'usb_down() { log "usb_down"; }'
    sed -n '/^stop_receiver() {$/,/^}$/p' "$LAUNCH_SRC"
    sed -n '/^take_over() {$/,/^}$/p' "$LAUNCH_SRC"
    echo 'take_over'
    echo '( while true; do sleep 1; done ) &'
    echo 'while true; do glassdeck-gpu 1000 & glassdeck-receiver 1000 & wait $!; done'
} > "$T/glassdeck-launch.sh"
chmod +x "$T/glassdeck-launch.sh"
grep -q "pgrep -f" "$T/glassdeck-launch.sh" || { echo "FAIL: no take_over() in $LAUNCH_SRC"; exit 1; }
grep -q "^stop_receiver() {" "$T/glassdeck-launch.sh" || { echo "FAIL: no stop_receiver() in $LAUNCH_SRC"; exit 1; }

fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }
stop_all() {
    pkill -f "$T/glassdeck-launch.sh"
    kill $(pidof glassdeck-receiver glassdeck-gpu) 2>/dev/null
}

setsid "$T/glassdeck-launch.sh" </dev/null >/dev/null 2>&1 &
sleep 1
first_receiver=$(pidof glassdeck-receiver)
first_renderer=$(pidof glassdeck-gpu)
first=$(pgrep -f "$T/glassdeck-launch.sh" | tr '\n' ' ')
check "the first launcher started one receiver" '[ -n "$first_receiver" ] && [ "$(echo $first_receiver | wc -w)" -eq 1 ]'
check "the first launcher took over from nothing" '! grep -q "taking over" "$T/log" 2>/dev/null'

echo older > "$T/started-with"
setsid "$T/glassdeck-launch.sh" </dev/null >/dev/null 2>&1 &
sleep 3
second_receiver=$(pidof glassdeck-receiver)
second_renderer=$(pidof glassdeck-gpu)
left=0
for pid in $first; do kill -0 "$pid" 2>/dev/null && left=1; done
check "the second launcher said it took over" 'grep -q "taking over from the launcher that was running" "$T/log"'
check "every process of the first launcher is gone" '[ "$left" -eq 0 ]'
check "the first receiver is gone, and one new one runs" '[ -n "$second_receiver" ] && [ "$second_receiver" != "$first_receiver" ] && [ "$(echo $second_receiver | wc -w)" -eq 1 ]'
check "the first renderer is gone, and one new one runs" '[ -n "$second_renderer" ] && [ "$second_renderer" != "$first_renderer" ] && [ "$(echo $second_renderer | wc -w)" -eq 1 ]'
check "the USB function was taken out" 'grep -q usb_down "$T/log"'
check "started-with was cleared, for the new receiver to write" '[ ! -e "$T/started-with" ]'

stop_all

# The launcher's first command leaves the folder it was started in: mount takes a source name that a
# file or folder there also has for that path.
first_command=$(grep -v '^#' "$LAUNCH_SRC" | grep -v '^$' | sed -n '1p')
check "the launcher starts by going to /" '[ "$first_command" = "cd /" ]'

rm -rf "$T"
exit "$fail"
