#!/bin/sh
# Checks, on a PC, the scripts that keep a way back to the stock launcher: glassdeck-bootstrap's
# postinst, the boot counter and glassdeck-restore-stock's postinst. They run against a scratch
# folder standing in for the keyboard's root (sh device/test-launcher-guards.sh).
set -u
PACKAGES=$(dirname "$0")/packages
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT

BINS=$T/bin
mkdir -p "$BINS"
for stub in sync adduser useradd; do printf '#!/bin/sh\nexit 0\n' > "$BINS/$stub"; done
printf '#!/bin/sh\nexit 1\n' > "$BINS/pgrep"
chmod +x "$BINS"/*
PATH="$BINS:$PATH"
export PATH

STOCK_TEXT='#!/bin/sh
start_garfield_with_watchdog &
start_garfunkel_with_watchdog'
OLD_STAND_IN_TEXT='#!/bin/sh
# an earlier build worded this differently
exec /usr/lib/glassdeck/glassdeck-launch.sh'

# A script with the keyboard's paths moved under $R.
rooted() {
    sed -e "s#/home/root#$R/home/root#g" -e "s#/usr/#$R/usr/#g" -e "s#/etc/#$R/etc/#g" "$1" > "$2"
}

new_root() {
    R=$T/root-$1
    LAUNCHER=$R/usr/bin/flux-weston-autolaunch.sh
    GLASSDECK=$R/home/root/glassdeck
    RESCUE=$GLASSDECK/rescue/flux-weston-autolaunch.sh
    ARMED=$GLASSDECK/armed
    GUARD=$R/etc/init.d/S04glassdeck-guard
    mkdir -p "$R/usr/bin" "$R/usr/lib/glassdeck" "$R/etc/init.d" "$R/home/root" "$R/scripts"
    echo 'glassdeck-renderer:x:1:1::/:/bin/false' > "$R/etc/passwd"
    cp "$PACKAGES"/glassdeck-bootstrap/data/usr/lib/glassdeck/* "$R/usr/lib/glassdeck/"
    rooted "$PACKAGES/glassdeck-bootstrap/data/usr/lib/glassdeck/S04glassdeck-guard" "$R/usr/lib/glassdeck/S04glassdeck-guard"
    rooted "$PACKAGES/glassdeck-bootstrap/control/postinst" "$R/scripts/bootstrap-postinst"
    rooted "$PACKAGES/glassdeck-restore-stock/control/postinst" "$R/scripts/restore-stock-postinst"
    printf '%s\n' "$STOCK_TEXT" > "$LAUNCHER"
    chmod +x "$LAUNCHER"
}
install() { sh "$R/scripts/bootstrap-postinst"; }
boot() { sh "$GUARD" start; }
restore_stock() { sh "$R/scripts/restore-stock-postinst"; }
is_stock() { [ "$(cat "$1")" = "$STOCK_TEXT" ]; }
is_stand_in() { grep -q 'glassdeck-launch\.sh' "$1"; }
# Makes every write of $1 fail, as a full disk would.
block_writes_to() { mkdir -p "$1.tmp/$(basename "$1")/x"; }

fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

new_root first-install
install
check "a first install succeeds" '[ $? -eq 0 ]'
check "a first install keeps the stock launcher as the rescue copy" 'is_stock "$RESCUE"'
check "a first install puts Glassdeck's launcher in place" 'is_stand_in "$LAUNCHER"'
check "a first install arms the boot counter" '[ "$(cat "$ARMED")" = 0 ] && [ -f "$GUARD" ]'

new_root update-with-new-stand-in
install
printf '%s\n' "$OLD_STAND_IN_TEXT" > "$LAUNCHER"
install
check "an update whose stand-in changed keeps the stock rescue copy" 'is_stock "$RESCUE"'
check "an update whose stand-in changed installs the new stand-in" 'cmp -s "$LAUNCHER" "$R/usr/lib/glassdeck/flux-weston-autolaunch.sh"'

new_root stand-in-as-rescue
install
printf '%s\n' "$OLD_STAND_IN_TEXT" > "$RESCUE"
printf '%s\n' "$OLD_STAND_IN_TEXT" > "$LAUNCHER"
install
check "an install refuses a rescue copy that is Glassdeck's stand-in" '[ $? -ne 0 ]'
check "a refused install leaves the launcher alone" '[ "$(cat "$LAUNCHER")" = "$OLD_STAND_IN_TEXT" ]'

new_root no-guard
block_writes_to "$GUARD"
install
check "an install that can't install the boot counter refuses" '[ $? -ne 0 ]'
check "an install without a boot counter leaves the stock launcher" 'is_stock "$LAUNCHER"'

new_root counting
install
boot
check "the first unconfirmed boot counts 1" '[ "$(cat "$ARMED")" = 1 ] && is_stand_in "$LAUNCHER"'
boot
check "the second unconfirmed boot counts 2" '[ "$(cat "$ARMED")" = 2 ] && is_stand_in "$LAUNCHER"'
boot
check "the third unconfirmed boot restores the stock launcher" 'is_stock "$LAUNCHER"'
check "a restore that worked disarms the boot counter" '[ ! -e "$ARMED" ] && [ ! -e "$GUARD" ]'

new_root count-not-kept
install
block_writes_to "$ARMED"
boot
check "a boot count that can't be kept restores the stock launcher at once" 'is_stock "$LAUNCHER" && [ ! -e "$GUARD" ]'

new_root restore-fails
install
echo 2 > "$ARMED"
block_writes_to "$LAUNCHER"
boot
check "a guard that couldn't restore stock says so" '[ $? -ne 0 ]'
check "a guard that couldn't restore stock stays armed" '[ -f "$ARMED" ] && [ -f "$GUARD" ]'
rm -rf "$LAUNCHER.tmp"
boot
check "the guard restores stock on the next boot" 'is_stock "$LAUNCHER" && [ ! -e "$GUARD" ]'

new_root rescue-missing
install
echo 2 > "$ARMED"
rm "$RESCUE"
boot
check "a guard with no rescue copy stays armed" '[ $? -ne 0 ] && [ -f "$ARMED" ] && [ -f "$GUARD" ]'

new_root restore-stock
install
restore_stock
check "restore-stock puts the stock launcher back and disarms" '[ $? -eq 0 ] && is_stock "$LAUNCHER" && [ ! -e "$ARMED" ] && [ ! -e "$GUARD" ]'

new_root restore-stock-fails
install
block_writes_to "$LAUNCHER"
restore_stock
check "a restore-stock that couldn't write the launcher fails" '[ $? -ne 0 ]'
check "a failed restore-stock keeps the boot counter" '[ -f "$ARMED" ] && [ -f "$GUARD" ]'

[ "$fail" -eq 0 ] && echo "all passed"
exit "$fail"
