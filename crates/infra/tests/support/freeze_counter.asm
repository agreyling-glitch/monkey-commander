// Disposable Magic Desk cartridge. Assemble with Kick Assembler -binfile.
* = $8000
    .word boot,boot
    .byte $c3,$c2,$cd,$38,$30
boot:
    sei
    cld
    lda #$37
    sta $01
    lda #$2f
    sta $00
    ldx #$ef
    txs
    lda #$7f
    sta $dc0d
    sta $dd0d
    lda $dc0d
    lda $dd0d
    ldx #0
copy:
    lda payload,x
    sta $7c00,x
    inx
    bne copy
    jmp $7c00
payload:
.pseudopc $7c00 {
    lda #$80
    sta $de00
    lda #$30
    sta $01
    lda #$b7
    sta $d94a                    // hidden RAM, distinct from colour RAM
    lda #$35
    sta $01
    lda #3
    sta $d94a
    lda #0
    sta $c100                    // hold counter when nonzero
    sta $c101
    sta $c102
    sta $c104                    // sample CPU registers when nonzero
    lda #$66
    sta $fffa
    lda #$78
    sta $fffe
    lda #$7c
    sta $fffb
    sta $ffff
    lda #48
    sta $d012
    lda #$1b
    sta $d011
    lda #1
    sta $d019
    sta $d01a
    jmp main
    .fill $7c50-*,0
    .text "MC-FREEZE-TEST01"
    .fill $7c66-*,0
    rti
    .fill $7c78-*,0
    pha
    lda #1
    sta $d019
    inc $c103                    // heartbeat, even when the counter is held
    lda $c100
    bne done
    inc $c101
    bne done
    inc $c102
done:
    pla
    rti
main:
    lda #$12
    ldx #$34
    ldy #$56
    sec
    cli
wait:
    bit $c104
    bpl wait
    sta $c105
    stx $c106
    sty $c107
    php
    pla
    sta $c108
    lda #$30
    sta $01
    lda $d94a
    tax
    lda #$35
    sta $01
    stx $c109
    lda $d94a
    and #15
    sta $c10a
    lda #0
    sta $c104
    jmp main
}
.fill payload+256-*,0
