// SYS828 at idle BASIC. Keep the loader inside the tape buffer.
// Kick Assembler 5.25 -binfile
* = $033c
.label cmd = $03ff
    sei
    cld
    lda #$7f
    sta $dc0d
    sta $dd0d
    lda $dc0d
    lda $dd0d
    lda #$0b
    sta $d011
ready:
    lda #$80
    sta cmd
poll:
    lda cmd
    cmp #$80
    beq poll
    cmp #$ff
    beq launch
    // Host sends the high byte of a hidden 4 KiB block.
    sta dest+2
    sta verify+2
    lda #$80
    sta source+2
    lda #$90
    sta echo+2
    lda #$30
    sta $01
    ldx #0
    ldy #16
next:
source:
    lda $8000,x
dest:
    sta $a000,x
verify:
    lda $a000,x
echo:
    sta $9000,x
    inx
    bne next
    inc source+2
    inc dest+2
    inc verify+2
    inc echo+2
    dey
    bne next
    lda #$37
    sta $01
    jmp ready
launch:
    ldx #$fb
    txs
    stx $cc
    jsr $fda3
    lda #$1b
    sta $d011
    cli
    jmp $6389
.fill cmd-*,0
.byte 0
