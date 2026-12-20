// Monkey Freeze 0.7. Type 1, bank zero freeze vector, temporary RAM transfer engine.
// Kick Assembler -binfile. Launcher patches mode at $9ef7 and token at $9ef8.
.encoding "ascii"
* = 0 "CRT"
.text "C64 CARTRIDGE   "
.byte 0,0,0,$40, 1,0, 0,1, 0,1
.fill 6,0
.text "MONKEY FREEZE 0.7"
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

// A six-byte stack routine keeps fetching instructions across the change
// between Ultimax ROMH and 8 KiB ROML. X retains the original SP. Both
// scratch areas are inside the existing 22-byte freeze stack allowance.
.macro remap(mode, entry) {
    tsx
    lda #>entry
    pha
    lda #<entry
    pha
    lda #$4c
    pha
    lda #$de
    pha
    lda #0
    pha
    lda #$8d
    pha
    lda #1
    pha
    txa
    sec
    sbc #6
    pha
    lda #mode
    rts
}
// Preserve DDR and port before exposing ROML and the VIC character ROM.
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
    bcc !+
exhausted:
    jmp exhausted
!:
    lda $00
    pha
    lda $01
    pha
    lda #$37
    sta $01
    lda #$2f
    sta $00
    // Ultimax hides the VIC character generator. Run this same bank
    // at $8000 instead of $e000 while waiting for PC commands.
    :remap($40, publish-$6000)
publish:
    txs
    ldy #7
!id:
    lda $9ef8,y
    pha
    dey
    bpl !id-
    lda #0
    pha
    lda #$a6
    pha
    tsx
waitPC:
    lda $0102,x
    cmp #$70
    bne !+
    jmp install-$6000
!:
    cmp #$5a
    bne waitPC
    // Enter Ultimax again so restoring an all-RAM CPU port cannot
    // unmap the code. Keep the original pins and DDR above the stub.
    txa
    clc
    adc #10
    tax
    txs
    :remap($03, unpark)
unpark:
    lda $0101,x
    sta $01
    lda $0102,x
    sta $00
    // Discard the mailbox. Replace it with a position-independent
    // trampoline just below the saved registers, then RTS into it.
    txa
    clc
    adc #2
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
    .fill $e200-*,$ff
install:
    // The PC has already preserved both pages. The transfer engine uses no
    // stack, so the host can replace page one while the CPU is parked.
    ldy #0
!copy:
    lda $8300,y
    sta $0200,y
    lda $8400,y
    sta $0300,y
    iny
    bne !copy-
    ldy #7
!token:
    lda $9ef8,y
    sta $03e0,y
    dey
    bpl !token-
    jmp $0200
park:
    // Keep the same normal VIC mapping when returning from a transfer.
    txs
    lda #$71
    sta $0102,x
    jmp waitPC-$6000
    .fill $e300-*,$ff
}
.label cmd=$03e8
.label ack=$03e9
.label nextSP=$03ea
.pseudopc $0200 {
    lda #$37
    sta $01
    lda #$2f
    sta $00
    lda #$42
    sta $de00
    lda #$70
    sta ack
idle:
    lda cmd
    beq idle
    cmp #$71
    bne !+
    ldx nextSP
    lda #0
    sta $de00
    jmp park-$6000
!:
    cmp #$40
    beq colours
    cmp #$50
    beq colours
    // $82..8f read RAM under ROM and I/O. $92..9f write RAM.
    and #15
    cmp #2
    bcc idle
    asl
    asl
    asl
    asl
    sta load+2
    sta store+2
    lda #$10
    sta from+2
    sta dest+2
    lda #$30
    sta $01
    ldy #0
    ldx #16
    lda cmd
    cmp #$90
    bcs from
load:
    lda $2000,y
dest:
    sta $1000,y
    iny
    bne load
    inc load+2
    inc dest+2
    dex
    bne load
    jmp done
from:
    lda $1000,y
store:
    sta $2000,y
    iny
    bne from
    inc from+2
    inc store+2
    dex
    bne from
    jmp done
colours:
    ldx #0
    cmp #$50
    bne !read+
!write:
    .for(var i=0;i<4;i++){
        lda $1000+256*i,x
        sta $d800+256*i,x
    }
    inx
    bne !write-
!read:
    .for(var i=0;i<4;i++){
        lda $d800+256*i,x
        and #15
        sta $1000+256*i,x
    }
    inx
    bne !read-
done:
    lda #$37
    sta $01
    lda cmd
    sta ack
    lda #0
    sta cmd
    jmp idle
    .fill $03e0-*,0
    .fill $0400-*,0
}
.pseudopc $e500 {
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
    .text "          MONKEY FREEZE  0.7            "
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
