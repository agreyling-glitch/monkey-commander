// Magic Desk bank 0. Banks 1..8 contain the 64 KiB RAM image.
// Kick Assembler: -binfile. No PC-side handshake is needed at boot.
.import source "wizball-clock.asm"
* = $8000
    .word boot,boot
    .byte $c3,$c2,$cd,$38,$30
boot:
    sei
    cld
    lda #$37
    sta $01
    ldx #$2f
    stx $00
    lda #$7f
    sta $dc0d
    sta $dd0d
    lda $dc0d
    lda $dd0d
    lda #0
    sta $d01a
    sta $d011
    ldx #0
install:
    lda $8100,x
    sta $0200,x
    inx
    bne install
    jmp $0200

finish:
    ldx #0
lastPages:
    lda $8200,x
    sta $0200,x
    lda $8900,x
    sta $0300,x
    lda $8400,x
    sta $d800,x
    lda $8500,x
    sta $d900,x
    lda $8600,x
    sta $da00,x
    lda $8700,x
    sta $db00,x
    inx
    bne lastPages
    // Restore CIA ports, directions, counters and control registers.
    ldx #7
cia:
    lda $8840,x
    sta $dc00,x
    lda $8850,x
    sta $dd00,x
    dex
    bpl cia
    ldx #1
control:
    lda $884e,x
    sta $dc0e,x
    lda $885e,x
    sta $dd0e,x
    dex
    bpl control
    ldx #$2e
vic:
    cpx #$1a
    beq skip
    cpx #$19
    beq skip
    lda $8800,x
    sta $d000,x
skip:
    dex
    bpl vic
    lda #15
    sta $d019
    lda $881a
    sta $d01a
    lda $8866
    beq generic
    jmp wizTailSetup
generic:
    lda #15
    sta $d418
    ldx #0
tail:
    lda tailCode,x
    sta $0100,x
    inx
    cpx #tailEnd-tailCode
    bne tail
    ldx $8863
    txs
    jmp $0100
tailCode:
    lda #$80
    sta $de00                     // permanently switch out Magic Desk
    lda #0                        // patched with saved 6510 DDR and port
    sta $00
    lda #0
    sta $01
    ldx #0
    ldy #0
    lda #0
    rti                           // use the original hardware IRQ frame
tailEnd:
.fill $80f0-*, 0
    .byte <(tailCode+6), <(tailCode+10), <(tailCode+14), <(tailCode+16), <(tailCode+18)
.fill $8100-*, 0
.pseudopc $0200 {
next:
    lda #$37
    sta $01
bank:
    lda #1
    sta $de00
    ldx #0
fetch:
    lda $8000,x
    sta $0300,x
    inx
    bne fetch
    lda #$80
    sta $de00
    lda #$30
    sta $01
    lda dest+2
    cmp #2
    beq advance
    cmp #3
    beq advance
    cmp #0
    bne store
    ldx #2                        // leave live CPU mapping alone
store:
    lda $0300,x
dest:
    .byte $9d,0,0                 // STA absolute,X (self-modified page)
    inx
    bne store
advance:
    inc fetch+2
    lda fetch+2
    cmp #$a0
    bne sameBank
    lda #$80
    sta fetch+2
    inc bank+1
sameBank:
    inc dest+2
    bne next
    lda #$37
    sta $01
    lda #0
    sta $de00
    jmp finish
}
.fill $8180-*, 0
wizTailSetup:
    :prepareClock()
    ldx #0
wizTail:
    lda $8300,x
    sta $0100,x
    inx
    cpx $8866
    bne wizTail
    jmp $0100
