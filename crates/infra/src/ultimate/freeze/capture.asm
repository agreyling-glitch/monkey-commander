// Kick Assembler: -binfile. The host installs this before arming the IRQ vector.
// The supported games run with RAM vectors and the cartridge switched out.
.import source "wizball-clock.asm"
* = $fe00
.label buffer = $fd00
.label regs = $ffd0              // A,X,Y,SP,DDR,port at hardware IRQ entry
.label command = $ffd6           // 0..15: read page, $80: idle, $fe: handoff, $ff: exit
.label state = $ffd7             // 0: armed, 1: parked, 2: returning, 3: stack handoff
.label original = $ffd8          // six original vector bytes
.label ticks = $ffde
.label wizball = $ffe1
    sta regs
    stx regs+1
    sty regs+2
    php
    tsx
    inx
    stx regs+3
    lda $00
    sta regs+4
    lda $01
    sta regs+5
    lda wizball
    beq parked
    :maskClock()
    lda #0
    sta $d418
parked:
    lda #1
    sta state
poll:
    lda command
    cmp #$fe
    beq leave
    cmp #$ff
    beq leave
    cmp #16
    bcc copy
    inc ticks
    bne poll
    inc ticks+1
    bne poll
    inc ticks+2
    lda ticks+2
    cmp #32                      // self-release on loss of the PC connection
    bcc poll
    bcs leave
copy:
    ora #$d0
    sta source+2
    lda #$30
    sta $01
    ldx #0
source:
    lda $d000,x
    sta buffer,x
    inx
    bne source
    lda regs+5
    sta $01
    lda #0
    sta ticks+2
    lda #$80
    sta command
    bne poll
leave:
    ldx #5
vectors:
    lda original,x
    sta $fffa,x
    dex
    bpl vectors
    lda wizball
    beq returned
    lda command
    cmp #$fe
    bne fallback
    lda #3
    sta state
    jmp $0100
fallback:
    lda $45cf
    ora $b94b
    sta $d418
    :awaitClockLine()
    :enableClock()
returned:
    lda #2
    sta state
    ldx regs+1
    ldy regs+2
    lda regs
    plp
    jmp (original+4)
