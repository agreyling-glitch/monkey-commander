// Monkey Freeze 0.6. Type 1, bank zero freeze vector, no resident C64 workspace.
// Kick Assembler -binfile. Launcher patches mode at $9ef7 and token at $9ef8.
.encoding "ascii"
* = 0 "CRT"
.text "C64 CARTRIDGE   "
.byte 0,0,0,$40, 1,0, 0,1, 0,1
.fill 6,0
.text "MONKEY FREEZE 0.6"
.fill $40-*,0
.macro chip(n) {
    .byte $43,$48,$49,$50
    .byte 0,0,$20,$10, 0,0, 0,n, $80,0, $20,0
}
:chip(0)
.pseudopc $8000 {
    .word boot,boot
    .byte $c3,$c2,$cd,$38,$30
boot:
    sei
    cld
    lda #$37
    sta $01
    lda #$2f
    sta $00
    lda $9ef7
    beq !basic+
    ldx #0
!demo:
    lda $9000,x
    sta $c000,x
    lda $9100,x
    sta $c100,x
    inx
    bne !demo-
    jmp $c000
!basic:
    ldx #7
!copy:
    lda cold,x
    sta $0200,x
    dex
    bpl !copy-
    jmp $0200
cold:
    lda #$46
    sta $de00
    jmp ($fffc)
    .fill $8100-*,$ff
}

// Ultimax. Never touch CIA interrupt latches or switch the 6510 port.
// Stack record ascending: ready, command, token, pins, DDR, Y X A P PCL PCH.
.pseudopc $e100 {
nmi:
    pha
    txa
    pha
    tya
    pha
    sei
    cld
    tsx
    // Six bytes consumed. Sixteen more pushes fit through stack offset zero.
    cpx #15
    bcc exhausted
    cpx #250
    bcs exhausted
    lda $00
    pha
    lda $01
    pha
    ldy #7
!id:
    lda $fef8,y
    pha
    dey
    bpl !id-
    lda #0
    pha
    lda #$a6
    pha
    tsx
!wait:
    lda $0102,x
    cmp #$5a
    bne !wait-
    // Discard the mailbox. Replace it with a position-independent
    // trampoline just below the saved registers, then RTS into it.
    txa
    clc
    adc #12
    tax
    txs
    ldy #13
!stub:
    lda stub,y
    pha
    dey
    cpy #1
    bne !stub-
    txa
    pha
    lda #$a2
    pha
    tsx
    lda #1
    pha
    txa
    pha
    rts
exhausted:
    // Never wrap another push through the live stack. Reset required.
    jmp exhausted
stub:
    ldx #0
    txs
    lda #$46
    sta $de00
    pla
    tay
    pla
    tax
    pla
    rti
    .fill $f000-*,$ff
}

// Independent raster test. No calls to the freezer, no monitor-owned memory.
.encoding "screencode_upper"
.pseudopc $c000 {
    lda #$46
    sta $de00
    ldx #$cf
    txs
    lda #$7f
    sta $dc0d
    sta $dd0d
    lda $dc0d
    lda $dd0d
    lda #3
    sta $dd02
    sta $dd00
    lda #0
    sta $d015
    sta $d020
    sta $d021
    sta $c1fe
    sta $c1ff
    lda #$14
    sta $d018
    lda #8
    sta $d016
    lda #$1b
    sta $d011
    ldx #0
!clear:
    lda #32
    .for(var i=0;i<4;i++){sta $0400+i*256,x}
    lda #3
    .for(var i=0;i<4;i++){sta $d800+i*256,x}
    inx
    bne !clear-
    ldx #119
!print:
    lda lines,x
    sta $0400+40*9,x
    dex
    bpl !print-
    lda #$35
    sta $01
    lda #<raster
    sta $fffe
    lda #>raster
    sta $ffff
    lda #<ignore
    sta $fffa
    lda #>ignore
    sta $fffb
    lda #200
    sta $d012
    lda #1
    sta $d019
    sta $d01a
    cli
    ldx #$5b
    ldy #$e3
    lda #$a7
loop:
    jsr spin
    jmp loop
spin:
    cmp #$a7
    bne fault
    cpx #$5b
    bne fault
    cpy #$e3
    bne fault
    rts
fault:
    sei
    lda #2
    sta $d020
    jmp fault
ignore:
    rti
raster:
    pha
    txa
    pha
    lda #1
    sta $d019
    inc $c1fe
    bne !+
    inc $c1ff
!:
    .for(var i=0;i<2;i++){
        lda $c1ff-i
        lsr
        lsr
        lsr
        lsr
        tax
        lda digits,x
        sta $0400+11*40+24+i*2
        lda $c1ff-i
        and #15
        tax
        lda digits,x
        sta $0400+11*40+25+i*2
    }
    pla
    tax
    pla
    rti
    .fill $c100-*,0
lines:
    .text "          MONKEY FREEZE  0.6            "
    .text "        INDEPENDENT RASTER TEST         "
    .text "            IRQ FRAME   0000            "
digits: .text "0123456789ABCDEF"
    .fill $c200-*,0
}
.pseudopc $9200 {
    .fill $9ef7-*,$ff
    .byte 0
    .fill 8,0
    .fill $9ff9-*,$ff
    .byte $a0
    .word nmi,boot,nmi
}
.for(var b=1;b<4;b++){
    :chip(b)
    .fill $1ff9,$ff
    .byte $a0+b
    .fill 6,$ff
}
