// Wizball samples D012 = $1f on its frame-period NMI. The original starts
// at line 30 with a longer first count, then repeats every $4cc8 PAL cycles.
.macro maskClock() {
    lda #1
    sta $dd0d
    lda $dd0d
}
.macro prepareClock() {
    :maskClock()
    lda #0
    sta $dd0e
    lda #$ff
    sta $dd04
    lda #$4c
    sta $dd05                 // load counter $4cff while stopped
    lda #$c7
    sta $dd04                 // steady-state latch $4cc7
}
.macro awaitClockLine() {
!high:
    bit $d011
    bpl !high-
!low:
    bit $d011
    bmi !low-
    lda #30
!line:
    cmp $d012
    bne !line-
}
.macro enableClock() {
    lda $dd0d
    lda #$81
    sta $dd0d
}
