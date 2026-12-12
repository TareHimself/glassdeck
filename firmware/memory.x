/* The image must end before the crash sector (recovery.rs) and the littlefs partition at
   15 MiB, which holds the factory calibration. A larger image fails to link instead of
   overwriting them.
   The top 2 KiB of RAM stay out of RAM: on every start the boot ROM copies boot2 to the last
   256 bytes and runs its stack down from below them. The crash slot sits just under that, where
   no start writes, so it outlives the reset. */
MEMORY {
    BOOT2 : ORIGIN = 0x10000000, LENGTH = 0x100
    FLASH : ORIGIN = 0x10000100, LENGTH = 0x00EFF000 - 0x100
    RAM   : ORIGIN = 0x20000000, LENGTH = 0x41800
    CRASH_SLOT : ORIGIN = 0x20041800, LENGTH = 0x100
}

EXTERN(BOOT2_FIRMWARE)

SECTIONS {
    .boot2 ORIGIN(BOOT2) :
    {
        KEEP(*(.boot2));
    } > BOOT2
} INSERT BEFORE .text;

/* Not after .bss: cortex-m-rt zeroes sections inserted there at startup. */
SECTIONS {
    .crash_slot ORIGIN(CRASH_SLOT) (NOLOAD) :
    {
        KEEP(*(.crash_slot));
    } > CRASH_SLOT
} INSERT BEFORE .text;
