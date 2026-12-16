// Enter through the KERNAL IRQ dispatcher with A, X, Y already on the stack.
// Only the high byte of $0314/5 changes, so arming is a single byte write.
* = $c131
.label regs = $c2d0
.label command = $c2d6
.label state = $c2d7
.label ticks = $c2d8
    sta regs
    stx regs+1
    sty regs+2
    php
    tsx
    inx
    stx regs+3
    lda #$ea
    sta $0315
    lda $00
    sta regs+4
    lda $01
    sta regs+5
    lda #1
    sta state
poll:
    lda command
    cmp #$ff
    beq leave
    cmp #48
    bcc copy
    inc ticks
    bne poll
    inc ticks+1
    bne poll
    inc ticks+2
    lda ticks+2
    cmp #32
    bcc poll
leave:
    lda #2
    sta state
    ldx regs+1
    ldy regs+2
    lda regs
    plp
    jmp $ea31
copy:
    cld
    clc
    adc #$d0
    sta source+2
    lda #$30
    sta $01
    ldx #0
source:
    lda $d000,x
    sta $c000,x
    inx
    bne source
    lda regs+5
    sta $01
    lda #0
    sta ticks+2
    lda #$80
    sta command
    bne poll
