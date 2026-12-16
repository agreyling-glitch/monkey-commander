// Replacement for the game-specific tail in bank 0 of restore.asm.
* = $8180
    ldx #3
tod:
    lda $8848,x
    sta $dc08,x
    dex
    bpl tod
    lda $dc0d
    lda #$81
    sta $dc0d
    lda #15
    sta $d418
    ldx #0
copy:
    lda tail,x
    sta $0100,x
    inx
    cpx #end-tail
    bne copy
    ldx $8863
    txs
    ldx $8864
    ldy $8865
    jmp $0100
tail:
    lda #$80
    sta $de00
    stx $00
    sty $01
    // Return via the standard KERNAL register pull and RTI.
    jmp $ea81
end:
