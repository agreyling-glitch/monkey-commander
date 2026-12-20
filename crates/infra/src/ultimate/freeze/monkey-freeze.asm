// Monkey Freeze 0.2 - original Action Replay type 1 hardware exercise.
// Kick Assembler: java -jar KickAss.jar monkey-freeze.asm -binfile -o monkey-freeze.crt
// The demo owns the whole machine. Neither interrupt path restores a game.
.encoding "ascii"
* = 0 "CRT"
.text "C64 CARTRIDGE   "
.byte 0,0,0,$40, 1,0, 0,1, 0,1
.fill 6,0
.text "MONKEY FREEZE 0.2"
.fill $40-*,0
.macro chip(n) {
    .byte $43,$48,$49,$50
    .byte 0,0,$20,$10, 0,0, 0,n, $80,0, $20,0
}
:chip(0)
.encoding "screencode_upper"
.label mode = $fa
.label low = $fb
.label high = $fc
.label count = $fd
.label cart = $de00
.label screen = $0400
.label state = screen+17*40+5
.label digits = screen+19*40+10

// Bank zero appears at $8000 on normal boot and $E000 in Ultimax.
// Copy the launcher and display before changing the mapping from low RAM.
.macro install(base) {
    sei
    cld
    ldx #$ff
    txs
    lda #$37
    sta $01
    lda #$2f
    sta $00
    lda #$7f
    sta $dc0d
    sta $dd0d
    lda $dc0d
    lda $dd0d
    lda #0
    sta $d01a
    sta $d011
    sta $d015
    ldx #0
!copy:
    .for(var i=2;i<8;i++){
        lda base+i*256,x
        sta i*256,x
    }
    .for(var i=12;i<16;i++){
        lda base+i*256,x
        sta i*256,x
    }
    .for(var i=0;i<4;i++){
        lda base+$800+i*256,x
        sta $d800+i*256,x
    }
    inx
    bne !copy-
    jmp $0200
}
.pseudopc $8000 {
    .word boot,boot
    .byte $c3,$c2,$cd,$38,$30
boot:
    lda #0
    sta mode
    sta low
    sta high
    sta count
    sta $f9
    :install($8000)
    .fill $8100-*, $ff
}
.pseudopc $e100 {
nmi:
        lda #1
        bne entry
irq:
        lda #2
entry:
        sta mode
        inc count
        :install($e000)
    .fill $e200-*, $ff
}
    .pseudopc $0200 {
start:
        lda #$42        // release freezer, keep register enabled
        sta cart
        lda #$03
        sta $dd02
        sta $dd00
        lda #$14
        sta $d018
        lda #$08
        sta $d016
        lda #0
        sta $d021
        sta $dc03
        lda #$ff
        sta $dc02
        lda #$fe
        sta $dc00
        lda #$1b
        sta $d011

        // Snapshot markers before changing banks or running any write tests.
        lda $f9
        cmp #$a6
        bne fresh
        jsr readFreeze
        jmp showBanks
fresh:
        lda #0
        sta mode
        sta count
        jsr probe
        jsr seed
showBanks:
        ldx #3
bank:
        lda bankSelect,x
        sta cart
        lda $9ff9
        cmp tag,x
        bne bankFail
        dex
        bpl bank
        ldx #0
        beq romStatus
bankFail:
        ldx #4
romStatus:
        ldy #0
!show:
        lda result,x
        sta screen+40+33,y
        lda ink,x
        sta $d800+40+33,y
        inx
        iny
        cpy #4
        bne !show-
        jsr render
        lda #$02
        sta cart
        lda #$35
        sta $01
        lda #<ignore
        sta $fffa
        lda #>ignore
        sta $fffb
        lda mode
        beq markReady
        ldx #29
!mark:
        lda frozen,x
        sta state,x
        dex
        bpl !mark-
        lda mode
        cmp #2
        bne !nmi+
        lda #9
        sta state+23
        lda #18
        sta state+24
        lda #17
        sta state+25
!nmi:
        lda #5
        sta $d020
        jmp draw
markReady:
        ldx #29
!showReady:
        lda ready,x
        sta state,x
        dex
        bpl !showReady-
armed:
        lda #6
        sta $d020
draw:
        ldx #0
        lda high
        jsr hex
        lda low
        jsr hex
        ldx #22
        lda count
        jsr hex
!release:
        lda $dc01
        and #$30
        cmp #$30
        bne !release-
poll:
        lda $dc01
        and #$10
        beq basic
        lda $dc01
        and #$20
        beq rearm
        lda mode
        bne poll
        lda $d012
        cmp #$f0
        bne poll
        inc low
        bne !+
        inc high
!:
        ldx #0
        lda high
        jsr hex
        lda low
        jsr hex
!wait:
        lda $d012
        cmp #$f0
        beq !wait-
        jmp poll
rearm:
        lda mode
        beq poll
        lda #$37
        sta $01
        jsr seed
        jsr render
        lda #$35
        sta $01
        lda #0
        sta mode
        jmp markReady
basic:
        lda #$37
        sta $01
        jsr cleanup
        lda #$06        // disable cartridge and release both mapping lines
        sta cart
        jmp ($fffc)
ignore:
        rti
hex:
        pha
        lsr
        lsr
        lsr
        lsr
        jsr nibble
        pla
        and #15
nibble:
        tay
        lda hexchars,y
        sta digits,x
        inx
        rts
hexchars: .text "0123456789ABCDEF"
bankSelect: .byte 0,8,16,24
tag: .byte $a0,$a1,$a2,$a3
ink: .byte 13,13,13,13,10,10,10,10
result: .text "PASSFAIL"
ready: .text  "  ARMED   /   PRESS FREEZER   "
frozen: .text "  FREEZE DETECTED  /   NMI    "
    .fill $0400-*, $ff
}
.pseudopc $8400 {
    .text "                                        "
    .text "  MONKEY FREEZE 0.2    ROM BANKS ....   "
    .text "  ------------------------------------  "
    .text "  DE ADDR  55 AA CPU SEP TEST BK  FR    "
    .text "  20 ----  -- --  --  -- .... --  --    "
    .text "  21 ----  -- --  --  -- .... --  --    "
    .text "  23 ----  -- --  --  -- .... --  --    "
    .text "  20 DF40  -- --  --  -- .... --  --    "
    .text "  22 DF40  -- --  --  -- .... --  --    "
    .text "  ------------------------------------  "
    .text "  ADDR  FIRST ERROR OR LAST BYTE        "
    .text "  CPU   3C KEPT / AA WRITE THROUGH      "
    .text "  SEP   AA AFTER HOST RAM CHANGED       "
    .text "  BK    5A AFTER ROM BANK SWITCH        "
    .text "  FR    A5 AFTER FREEZER BUTTON         "
    .text "                                        "
    .text "    +------------------------------+    "
    .text "       TESTING RAM / PLEASE WAIT        "
    .text "    +------------------------------+    "
    .text "   FRAME  0000         FREEZES  00      "
    .text "                                        "
    .text "   F1  BASIC          F3  RE-ARM        "
    .text "   PRESS FREEZER WHEN ARMED             "
    .text "                                        "
    .text "                                        "
    .fill $8800-*,32
    .var colors=List()
    .eval colors.add(1,1,14,3,15,15,15,15,15,14,12,15,15,15,15,1,3,7,3,1,1,3,12,1,1)
    .for(var i=0;i<25;i++){
        .var ink=colors.get(i)
        .fill 40,ink
    }
    .fill $8c00-*,0
}

// Test from $0c00, inside the low 4 KiB visible even in Ultimax.
// Results at $0800 survive the interrupt trampoline's code and display copy.
.label ptr = $e0
.label host = $e2
.label saved = $e3
.label valid = $f9
.label pending = $f8
.label addrLo = $0800
.label addrHi = $0810
.label first = $0820
.label second = $0830
.label under = $0840
.label separate = $0850
.label bankRead = $0860
.label freezeRead = $0870
.label original = $0880
.label backing = $0890
.label status = $08a0
.label row = $e4
.label color = $e5
.label grid = $0400+4*40
.label paint = $d800+4*40
.pseudopc $0c00 {
maps: .byte $20,$21,$23,$20,$22
markers: .byte 0,1,2,$40,$41
pages: .byte $80,$80,$80,$df,$df
offset: .byte 0,40,80,120,160

// Expose underlying C64 RAM. For DFxx the CPU port must hide I/O too.
// Return to $37 before touching the cartridge register.
hostOn:
    lda #2
    sta cart
    lda #$30
    sta $01
    rts
cartOn:
    lda #$37
    sta $01
    lda maps,x
    sta cart
    rts
normal:
    lda #$37
    sta $01
    lda #2
    sta cart
    rts

probe:
    ldx #0
    ldy #0
nextRow:
    lda pages,x
    sta ptr+1
    lda #0
    cpx #3
    bcc !+
    lda #$40
!:
    sta ptr
nextCell:
    jsr hostOn
    lda (ptr),y
    sta host
    lda #$3c
    sta (ptr),y
    jsr cartOn
    lda (ptr),y
    sta saved
    lda #$55
    sta (ptr),y
    lda (ptr),y
    sta first,x
    lda #$aa
    sta (ptr),y
    lda (ptr),y
    sta second,x
    jsr hostOn
    lda (ptr),y
    sta under,x
    lda #$3c
    sta (ptr),y
    jsr cartOn
    lda (ptr),y
    sta separate,x
    lda saved
    sta (ptr),y
    jsr hostOn
    lda host
    sta (ptr),y
    jsr normal
    lda #4
    sta status,x
    lda first,x
    cmp #$55
    bne finishRow
    lda second,x
    cmp #$aa
    bne finishRow
    lda separate,x
    cmp #$aa
    bne finishRow
    cpx #3
    bcs passed
    lda ptr+1
    cmp #$9f
    bne advance
    lda ptr
    cmp #$ff
    beq passed
advance:
    inc ptr
    bne !+
    inc ptr+1
!:
    jmp nextCell
passed:
    lda #0
    sta status,x
finishRow:
    lda ptr
    sta addrLo,x
    lda ptr+1
    sta addrHi,x
    inx
    cpx #5
    beq !+
    jmp nextRow
!:
    rts

marker:
    lda markers,x
    sta ptr
    lda pages,x
    sta ptr+1
    ldy #0
    rts
// One distinct marker cell per mode. A fresh C64 sentinel prevents
// accidental write-through from passing either retention check.
seed:
    lda #0
    sta valid
    sta pending
    ldx #4
!loop:
    jsr marker
    jsr hostOn
    lda (ptr),y
    sta backing,x
    jsr cartOn
    lda (ptr),y
    sta original,x
    lda #$5a
    sta (ptr),y
    jsr hostOn
    lda #$3c
    sta (ptr),y
    jsr normal
    lda #$18
    sta cart
    lda $9ff9
    jsr cartOn
    lda (ptr),y
    sta bankRead,x
    lda #$a5
    sta (ptr),y
    jsr hostOn
    lda #$3c
    sta (ptr),y
    jsr normal
    dex
    bpl !loop-
    lda #$a6
    sta valid
    rts
readFreeze:
    ldx #4
!loop:
    jsr marker
    jsr cartOn
    lda (ptr),y
    sta freezeRead,x
    dex
    bpl !loop-
    lda #1
    sta pending
cleanup:
    lda valid
    cmp #$a6
    bne !done+
    lda #0
    sta valid
    ldx #0
!loop:
    jsr marker
    jsr cartOn
    lda original,x
    sta (ptr),y
    jsr hostOn
    lda backing,x
    sta (ptr),y
    jsr normal
    inx
    cpx #5
    bne !loop-
!done:
    rts

render:
    lda #0
    sta row
drawRow:
    lda #1
    sta color
    ldy row
    ldx offset,y
    lda addrHi,y
    jsr number
    ldy row
    lda addrLo,y
    jsr number
    inx
    inx
    ldy row
    lda first,y
    cmp #$55
    jsr check
    inx
    ldy row
    lda second,y
    cmp #$aa
    jsr check
    inx
    inx
    ldy row
    lda #7
    sta color
    lda under,y
    cmp #$3c
    beq !known+
    cmp #$aa
    beq !known+
    lda #10
    sta color
    lda under,y
!known:
    jsr number
    inx
    inx
    ldy row
    lda separate,y
    cmp #$aa
    jsr check
    inx
    ldy row
    lda status,y
    tay
    .for(var k=0;k<4;k++){
        lda result,y
        sta grid+5,x
        lda ink,y
        sta paint+5,x
        inx
        iny
    }
    inx
    ldy row
    lda bankRead,y
    cmp #$5a
    jsr check
    inx
    inx
    lda pending
    beq !wait+
    ldy row
    lda freezeRead,y
    cmp #$a5
    jsr check
    jmp !next+
!wait:
    lda #$2d
    sta grid+5,x
    sta grid+6,x
    lda #12
    sta paint+5,x
    sta paint+6,x
!next:
    inc row
    lda row
    cmp #5
    beq !+
    jmp drawRow
!:
    rts

check:
    beq !ok+
    ldy #10
    bne !set+
!ok:
    ldy #13
!set:
    sty color
number:
    pha
    lda color
    sta paint+5,x
    sta paint+6,x
    pla
    pha
    lsr
    lsr
    lsr
    lsr
    jsr digit
    pla
    and #15
digit:
    tay
    lda hexchars,y
    sta grid+5,x
    inx
    rts
    .fill $1000-*,0
}
.pseudopc $9000 {
    .fill $9ff9-*,$ff
    .byte $a0
    .word nmi,boot,irq
}
.for(var b=1;b<4;b++){
    :chip(b)
    .fill $1ff9,$ff
    .byte $a0+b
    .fill 6,$ff
}
