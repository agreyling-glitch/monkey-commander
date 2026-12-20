// Monkey Freeze 0.5 - original Action Replay type 1 hardware exercise.
// Kick Assembler: java -jar KickAss.jar monkey-freeze-05.asm -binfile -o monkey-freeze-05.crt
// Disposable, controlled RTI test only. Not a general-purpose game freezer.
.encoding "ascii"
* = 0 "CRT"
.text "C64 CARTRIDGE   "
.byte 0,0,0,$40, 1,0, 0,1, 0,1
.fill 6,0
.text "MONKEY FREEZE 0.5"
.fill $40-*,0
.macro chip(n) {
    .byte $43,$48,$49,$50
    .byte 0,0,$20,$10, 0,0, 0,n, $80,0, $20,0
}
:chip(0)
.encoding "screencode_upper"

.label cart=$de00
.label scr=$0400
.label palette=$d800
.label permits=$50
.label resumed=$51
.label stops=$52
.label returns=$53
.label faults=$54
.label variant=$55
.label crc=$56
.label baseline=$58
.label frozen=$5a
.label vector=$5b
.label old=$60    // A, X, Y, pre-interrupt SP, status, PC low/high, DDR, port pins
.label pc=old+5
.label actual=$70
.label patch=$80
.label shadow=$b0
.label ticks=$90
.label before=$94
.label addr=$a0
.label task=$2000
.label reference=$2100
.label backup=$4000
.label frames=scr+12*40+11
.label tab=scr+16*40+4
.const width=32

.pseudopc $8000 {
    .word boot,boot
    .byte $c3,$c2,$cd,$38,$30
boot:
    sei
    cld
    ldx #$3f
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
    sta $d021
    sta $dc03
    sta permits
    sta ticks
    sta ticks+1
    sta ticks+2
    sta resumed
    sta stops
    sta returns
    sta faults
    sta frozen
    lda #$ff
    sta $dc02
    lda #$fe
    sta $dc00
    lda #3
    sta $dd02
    sta $dd00
    lda #$14
    sta $d018
    lda #8
    sta $d016
    ldx #0
!copy:
    .for(var i=2;i<16;i++){
        lda $8000+i*256,x
        sta i*256,x
    }
    .for(var i=0;i<4;i++){
        lda $9100+i*256,x
        sta $d800+i*256,x
    }
    lda $9000,x
    sta task,x
    sta reference,x
    inx
    bne !copy-
!extra:
    lda $9500,x
    sta $1000,x
    lda $9600,x
    sta $1100,x
    lda $9e00,x
    sta $1900,x
    inx
    bne !extra-
    lda #0
    sta $1f00
    jmp install
    .fill $8100-*, $ff
}

// Capture before TXS, calls, or writes to the interrupted stack. This demo
// always uses SP=$ff and a separate monitor stack ($0100..$013f).
.pseudopc $e100 {
nmi:
    sta old
    lda #0
    beq enter
irq:
    sta old
    lda #3
enter:
    stx old+1
    sty old+2
    sta vector
    tsx
    inx
    inx
    inx
    stx old+3
    lda $01fd
    sta old+4
    lda $01fe
    sta pc
    lda $01ff
    sta pc+1
    lda $00
    sta old+7
    lda $01
    sta old+8
    sei
    cld
    ldx #$3f
    txs
    lda #$37
    sta $01
    lda #$2f
    sta $00
    lda permits
    cmp #$a6
    bne abort
    lda #0
    sta permits
    ldx #8
!mirror:
    lda old,x
    sta shadow,x
    dex
    bpl !mirror-
    jmp caught
abort:
    // Unexpected button during startup or while already in the monitor.
    // Transfer to low RAM before removing Ultimax.
    ldx #7
!:
    lda resetCode,x
    sta $0100,x
    dex
    bpl !-
    jmp $0100
resetCode:
    lda #$46
    sta cart
    jmp ($fffc)
    .fill $e200-*, $ff
}

// CRC-16/CCITT-FALSE, initial $ffff, table generated at assembly time.
.function ccitt(value) {
    .var c=value*256
    .for(var i=0;i<8;i++){
        .if((c & $8000)!=0) { .eval c=((c<<1)^$1021)&$ffff }
        else { .eval c=(c<<1)&$ffff }
    }
    .return c
}
.pseudopc $0200 {
crcLow: .fill 256,<ccitt(i)
crcHigh: .fill 256,>ccitt(i)
}
.pseudopc $8400 {
    .text "                                        "
    .text "   MONKEY FREEZE  0.5    /    PC LINK   "
    .text "   ----------------------------------   "
    .text "   CART RAM  8192   ...    CRC  ----    "
    .text "   C64  RAM  8192   ...    MAP    23    "
    .text "   FREEZE RETAIN    ...    ROM   ...    "
    .text "   CODE + STACK     ...    LINK  ...    "
    .text "                                        "
    .text "   A   --    X   --    Y   --           "
    .text "   PC  ----  SP  --    P   --           "
    .text "   DDR --    IO  --    VIA ---          "
    .text "                                        "
    .text "   FRAMES  000000       FREEZES  00     "
    .text "   RESUMES     00       CPU      ...    "
    .text "                                        "
    .text "   +--------------------------------+   "
    .text "     CHECKING BOTH RAM WINDOWS ...      "
    .text "   +--------------------------------+   "
    .text "                                        "
    .text "   F3  RESUME         F5  RAM CHECK     "
    .text "   F1  EXIT TO BASIC                    "
    .text "                                        "
    .text "   CONTROLLED TEST  /  NO GAME SAVES    "
    .text "                                        "
    .text "                                        "
    .fill $8800-*,32
}

// Monitor and verifier must fit below $1000, visible under mapping $23.
.pseudopc $0800 {
init:
    lda #$1b
    sta $d011
    lda #6
    sta $d020
    ldx #3
!bank:
    lda banks,x
    sta cart
    lda $9ff9
    cmp tags,x
    bne !bad+
    dex
    bpl !bank-
    jmp !ok+
!bad:
    lda #$10
    sta faults
!ok:
    lda #2
    sta cart
    lda faults
    ldx #5*40+33
    jsr result
    ldx #$40
!guards:
    txa
    eor #$c7
    sta $0100,x
    inx
    bne !guards-
    // Keep a reference of all underlying bytes before the first cart write.
    ldx #0
!save:
    .for(var page=0;page<32;page++){
        lda $8000+page*256,x
        sta backup+page*256,x
    }
    inx
    beq !saved+
    jmp !save-
!saved:
    lda #0
    sta variant
    jsr fill
    jsr verify
    inc variant
    jsr fill
    jsr verify
    lda crc
    sta baseline
    lda crc+1
    sta baseline+1
    jsr checkTask
    jsr showRam
    lda faults
    bne failed
    lda #0
    jsr banner
    jsr runningPC
    lda #$35
    sta $01
    lda #<ignore
    sta $fffa
    lda #>ignore
    sta $fffb
    ldx #$ff
    txs
    lda #$a6
    sta permits
    ldy #$a3
    ldx #$17
    jmp task
ignore:
    rti
basic:
    sei
    lda #$ee
    sta $1f00
    lda #0
    sta permits
    lda #$37
    sta $01
    lda #6
    sta cart
    jmp ($fffc)
failed:
    lda #2
    sta $d020
    lda #96
    jsr banner
!:
    lda $dc01
    and #$10
    bne !-
    jmp basic

// Across the two passes, each address gets a unique ordered pair.
// Any alias must disturb one pass. Change banks before checking each fill.
fill:
    lda #$23
    sta cart
    jsr begin
!byte:
    jsr pattern
    sta (addr),y
    iny
    bne !byte-
    inc addr+1
    lda addr+1
    cmp #$a0
    bne !byte-
    lda #$18
    sta cart
    lda $9ff9
    lda #2
    sta cart
    rts
begin:
    ldy #0
    sty addr
    lda #$80
    sta addr+1
    rts
pattern:
    tya
    ldx variant
    beq !first+
    eor addr+1
    eor #$a5
    rts
!first:
    eor #$5a
    rts

verify:
    lda #$23
    sta cart
    lda #$ff
    sta crc
    sta crc+1
    jsr begin
!byte:
    jsr pattern
    cmp (addr),y
    beq !match+
    lda faults
    ora #1
    sta faults
!match:
    lda (addr),y
    eor crc+1
    tax
    lda crcHigh,x
    eor crc
    sta crc+1
    lda crcLow,x
    sta crc
    iny
    bne !byte-
    inc addr+1
    lda addr+1
    cmp #$a0
    bne !byte-
    lda #2
    sta cart
    // Check every underlying byte, even on a failed readback.
    lda #$40
    sta $a3
    sty $a2
    jsr begin
!compare:
    lda (addr),y
    cmp ($a2),y
    beq !same+
    lda faults
    ora #2
    sta faults
!same:
    iny
    bne !compare-
    inc $a3
    inc addr+1
    lda addr+1
    cmp #$a0
    bne !compare-
    rts

caught:
    lda #$42
    sta cart
    inc stops
    lda #1
    sta frozen
    ldx #2
!:
    lda ticks,x
    sta before,x
    dex
    bpl !-
    lda #7
    sta $d020
    lda #' '
    sta scr+13*40+33
    sta scr+13*40+34
    sta scr+13*40+35
    lda #128
    jsr banner
    jsr display
    jsr validate
    jsr link
    jsr checkTask
    jsr showRam
    lda faults
    bne reject
release:
    lda #32
    jsr banner
    lda $dc01
    and #$70
    cmp #$70
    bne release
    jmp prepare
keys:
    lda $dc01
    and #$10
    bne !+
    jmp basic
!:
    lda $dc01
    and #$40
    bne !+
    jsr clearLink
    lda #128
    jsr banner
    jsr validate
    jsr checkTask
    jsr showRam
    lda faults
    beq release
reject:
    jmp failed
!:
    lda $dc01
    and #$20
    beq resumePC
    jmp pollPC
resumePC:
    jsr clearLink
    lda #160
    jsr banner
    jsr validate
    jsr checkTask
    jsr showRam
    lda faults
    beq !+
    jmp failed
!:
    // Only this dedicated test page can be instrumented. Put a temporary
    // JMP at the exact stacked PC. The IRQ frame itself is never redirected.
    ldy #2
!:
    lda (pc),y
    sta patch,y
    lda hook,y
    sta (pc),y
    dey
    bpl !-
    lda old+8
    sta $01
    lda old+7
    sta $00
    ldx #$fc
    txs
    ldx old+1
    ldy old+2
    lda old
    rti
hook:
    jmp arrived

// JMP, STA, STX and STY leave processor flags untouched. Compare the
// actual status after RTI, ignoring the synthetic PHP break bit.
arrived:
    sta actual
    stx actual+1
    sty actual+2
    php
    pla
    and #$ef
    sta actual+4
    tsx
    stx actual+3
    lda $00
    sta actual+7
    lda $01
    sta actual+8
    sei
    cld
    ldx #$3f
    txs
    ldy #2
!:
    lda patch,y
    sta (pc),y
    dey
    bpl !-
    ldx #8
!:
    cpx #6
    beq !skip+
    cpx #5
    beq !skip+
    lda actual,x
    cmp old,x
    bne cpuBad
!skip:
    dex
    bpl !-
    lda #2
    sta frozen
    jsr checkTask
    jsr verify
    jsr showRam
    lda faults
    bne cpuBad
    lda #1
    sta resumed
    lda #0
    sta frozen
    ldx #$ff
    txs
    lda old+4
    pha
    lda actual
    ldx actual+1
    ldy actual+2
    plp
    jmp (pc)
// Called only by the resumed task after its frame counter has advanced.
continued:
    ldx #$3f
    txs
    lda #0
    sta resumed
    inc returns
    ldx #113
    jsr lowerResult
    lda returns
    ldx #95
    jsr lowerHex
    lda #5
    sta $d020
    lda #64
    jsr banner
    jsr runningPC
    ldx #$ff
    txs
    ldx #$17
    ldy actual+2
    lda #$a6
    sta permits
    jmp afterFrame
cpuBad:
    lda #1
    ldx #113
    jsr lowerResult
    jmp failed

validate:
    jsr verify
    lda crc
    cmp baseline
    bne !bad+
    lda crc+1
    cmp baseline+1
    beq !+
!bad:
    lda faults
    ora #1
    sta faults
!:
    lda faults
    and #1
    ldx #220
    jmp result

// Prove the register block can be transferred through cartridge RAM.
// Verify the saved pattern first and restore the nine displaced bytes.
link:
    lda faults
    bne !bad+
    lda #$23
    sta cart
    ldx #8
!store:
    lda $8000,x
    sta $a4,x
    lda old,x
    sta $8000,x
    dex
    bpl !store-
    lda #2
    sta cart
    lda #$23
    sta cart
    ldx #8
!read:
    lda $8000,x
    cmp old,x
    beq !ok+
    lda faults
    ora #8
    sta faults
!ok:
    lda $a4,x
    sta $8000,x
    dex
    bpl !read-
    lda #2
    sta cart
    jsr verify
    lda faults
    beq !show+
!bad:
    lda #1
!show:
    ldx #33
    jmp midResult

checkTask:
    ldx #0
!compare:
    lda task,x
    cmp reference,x
    bne !bad+
    inx
    bne !compare-
    ldx #$40
!stack:
    txa
    eor #$c7
    cmp $0100,x
    bne !bad+
    inx
    cpx #$fd
    bne !stack-
    lda frozen
    beq !done+
    ldx #2
!:
    lda ticks,x
    cmp before,x
    bne !bad+
    dex
    bpl !-
    ldx #8
!mirror:
    lda old,x
    cmp shadow,x
    bne !bad+
    dex
    bpl !mirror-
    lda old+3
    cmp #$ff
    bne !bad+
    lda pc+1
    cmp #>task
    bne !bad+
    lda pc
    cmp #<taskEnd
    bcs !bad+
    // Only check live stack slots. PHP reuses the spent frame after RTI.
    lda frozen
    cmp #2
    beq !done+
    lda $01fd
    cmp old+4
    bne !bad+
    lda $01fe
    cmp pc
    bne !bad+
    lda $01ff
    cmp pc+1
    bne !bad+
    jmp !done+
!bad:
    lda faults
    ora #4
    sta faults
!done:
    rts

// Screen and colour helpers. Row offsets keep indices within one page.
showRam:
    lda faults
    and #1
    ldx #140
    jsr result
    lda faults
    and #2
    ldx #180
    jsr result
    lda faults
    and #4
    ldx #20
    jsr midResult
    lda crc+1
    ldx #152
    jsr topHex
    lda crc
    ldx #154
    jmp topHex

display:
    ldx #8
!regs:
    stx $af
    lda positions,x
    tax
    ldy $af
    lda old,y
    jsr midHex
    ldx $af
    dex
    bpl !regs-
    ldx vector
    ldy #0
!type:
    lda sources,x
    sta scr+10*40+27,y
    inx
    iny
    cpy #3
    bne !type-
    lda stops
    ldx #73
    jmp lowerHex

.macro statusLine(base) {
    cmp #0
    beq !+
    ldy #3
    bne !write+
!:
    ldy #0
!write:
    .for(var i=0;i<3;i++){
        lda labels,y
        sta scr+base+i,x
        lda inks,y
        sta palette+base+i,x
        iny
    }
    rts
}
result: :statusLine(0)
midResult: :statusLine(240)
lowerResult: :statusLine(440)
.macro outHex(base) {
    pha
    lsr
    lsr
    lsr
    lsr
    tay
    lda digits,y
    sta scr+base,x
    pla
    and #15
    tay
    lda digits,y
    sta scr+base+1,x
    rts
}
topHex: :outHex(0)
midHex: :outHex(240)
lowerHex: :outHex(440)

banner:
    tax
    ldy #0
!:
    lda messages,x
    sta tab,y
    inx
    iny
    cpy #width
    bne !-
    rts
banks: .byte 0,8,16,24
tags: .byte $a0,$a1,$a2,$a3
positions: .byte 87,97,107,137,147,129,127,167,177
sources: .text "NMIIRQ"
labels: .text "OK BAD"
inks: .byte 13,13,13,10,10,10
digits: .text "0123456789ABCDEF"
messages:
    .text "    ARMED  /  PRESS FREEZER     "
    .text " FROZEN / PC LINK OR F3 RESUME  "
    .text "  RESUMED OK  /  PRESS FREEZER  "
    .text " CHECK FAILED  /  F1 FOR BASIC  "
    .text "      VERIFYING RAM + STACK     "
    .text "     CHECKING INTERRUPT RETURN  "
    .fill $1000-*,0
}
.pseudopc $2000 {
// The controlled program uses no subroutines or stack. It stays in one
// page, including a two-byte margin for the temporary verifier jump.
run:
    lda $dc01
    and #$10
    bne !+
    jmp basic
!:
    lda $d012
    cmp #$f0
    bne run
    inc ticks
    bne !+
    inc ticks+1
    bne !+
    inc ticks+2
!:
    .for(var i=0;i<3;i++){
        lda ticks+2-i
        lsr
        lsr
        lsr
        lsr
        tax
        lda counterDigits,x
        sta frames+i*2
        lda ticks+2-i
        and #15
        tax
        lda counterDigits,x
        sta frames+i*2+1
    }
    ldx #$17
    lda resumed
    beq afterFrame
    lda ticks
    cmp before
    bne !+
    lda ticks+1
    cmp before+1
    bne !+
    lda ticks+2
    cmp before+2
    beq afterFrame
!:
    jmp continued
afterFrame:
    iny
!wait:
    lda $d012
    cmp #$f0
    beq !wait-
    jmp run
taskEnd:
    nop
    nop
counterDigits: .text "0123456789ABCDEF"
    .fill $2100-*,0
}
.pseudopc $9100 {
    .var colors=List()
    .eval colors.add(1,1,14,15,15,15,15,1,3,3,3,1,1,1,1,14,7,14,1,3,3,1,12,1,1)
    .for(var i=0;i<25;i++){
        .var ink=colors.get(i)
        .fill 40,ink
    }
    .fill $9500-*,0
}
// The demo owns $1f00 (mailbox), $3000 (colour mirror / transfer buffer)
// and $c0..c3. No stack use between taking the CRC and leaving the link.
.label box=$1f00
.label request=box+24
.label ack=box+25
.label src=$c0
.label sum=$c2
.label stage=$3000
.macro update(c) {
    eor c+1
    tax
    lda crcHigh,x
    eor c
    sta c+1
    lda crcLow,x
    sta c
}
.macro digestImage() {
    lda #$30
    sta $01
    lda #0
    sta src
    sta src+1
    sta sum
    sta sum+1
    lda #$ff
    sta box+32
    sta box+33
    // Logical addresses 0 and 1 contain the interrupted DDR and port.
    lda old+7
    :update(box+32)
    lda old+8
    :update(box+32)
    ldy #2
!zero:
    lda $0000,y
    :update(box+32)
    iny
    bne !zero-
    // Move scratch into the already digested page, restoring the mailbox.
    lda box+32
    sta sum
    lda box+33
    sta sum+1
    sty box+32
    sty box+33
    inc src+1
!digest:
    lda (src),y
    :update(sum)
    iny
    bne !digest-
    inc src+1
    bne !digest-
    lda #$37
    sta $01
    lda sum
    sta box+22
    lda sum+1
    sta box+23
    sty sum
    sty sum+1
    ldx #8
!regs:
    lda old,x
    sta box+9,x
    dex
    bpl !regs-
    lda stops
    sta box+18
    ldx #2
!ticks:
    lda before,x
    sta box+19,x
    dex
    bpl !ticks-
    ldx #7
!token:
    lda $19f8,x
    sta box+1,x
    dex
    bpl !token-
}
.pseudopc $1000 {
clearLink:
    lda #0
    tax
!clear:
    sta box,x
    .for(var i=4;i<16;i++){
        sta stage+i*256,x
    }
    inx
    bne !clear-
!colour:
    .for(var i=0;i<4;i++){
        lda palette+i*256,x
        and #15
        sta stage+i*256,x
    }
    inx
    bne !colour-
    rts
prepare:
    jsr clearLink
    :digestImage()
    lda #$a4
    sta box
pollPC:
    jmp dispatch
handle:
    beq !local+
    cmp #$ff
    bne !+
    jmp resumePC
!:
    cmp #$80
    bcc !local+
    cmp #$90
    bcs !local+
    cmp #$83
    bne !stage+
!local:
    jmp keys
!stage:
    asl
    asl
    asl
    asl
    sta src+1
    lda #$30
    sta $01
    ldy #0
    // For block zero src is zero when copied, before any increments.
    .for(var i=0;i<16;i++){
!copy:
        lda (src),y
        sta stage+i*256,y
        iny
        bne !copy-
        inc src+1
    }
    sty src+1
    lda #$37
    sta $01
    lda request
    sta ack
    sty request
    jmp keys
runningPC:
    ldx #7
!id:
    lda $19f8,x
    sta box+1,x
    dex
    bpl !id-
    lda #$a5
    sta box
    rts
    .fill $1200-*,0

// Run from bank zero while installing the additional monitor pages.
}
.pseudopc $9700 {
install:
    ldx #0
!copy:
    .for(var i=0;i<7;i++){
        lda $9700+i*256,x
        sta $1200+i*256,x
    }
    inx
    bne !copy-
    jmp init
    .fill $9800-*,0
}
.pseudopc $1300 {
dispatch:
    lda request
    cmp #$40
    beq startRestore
    lda request
    jmp handle
startRestore:
    lda ack
    cmp #$8f
    beq !+
    jmp keys
!:
    lda #$40
    sta ack
    lda #0
    sta request
// Once loading starts, only BASIC is available until PC verification.
locked:
    lda $dc01
    and #$10
    bne !+
    jmp basic
!:
    lda request
    cmp #$50
    bcc locked
    cmp #$60
    bcs locked
    cmp #$53
    bne !+
    jmp finishRestore
!:
    cmp #$50
    beq lowBlock
    cmp #$51
    beq monitorBlock
    asl
    asl
    asl
    asl
    sta src+1
    lda #$30
    sta $01
    ldy #0
    sty src
    sty sum
    lda #>stage
    sta sum+1
!page:
    lda (sum),y
    sta (src),y
    iny
    bne !page-
    inc src+1
    inc sum+1
    lda sum+1
    cmp #$40
    bne !page-
    sty src+1
    sty sum+1
    lda #$37
    sta $01
doneRestore:
    lda request
    sta ack
    lda #0
    sta request
    jmp locked
lowBlock:
    // Keep the live CPU port and identical executable pages. No stack use.
    ldx #2
!zero:
    lda stage,x
    sta $00,x
    inx
    bne !zero-
!low:
    .for(var i=1;i<8;i++){
        lda stage+i*256,x
        sta i*256,x
    }
    inx
    bne !low-
    jmp doneRestore
monitorBlock:
    // The active monitor, session identifier and mailbox remain resident.
    ldx #0
!upper:
    .for(var i=10;i<15;i++){
        lda stage+i*256,x
        sta $1000+i*256,x
    }
    inx
    bne !upper-
    ldx #$f7
!tail:
    lda stage+$900,x
    sta $1900,x
    dex
    cpx #$ff
    bne !tail-
    jmp doneRestore
finishRestore:
    ldx #0
!palette:
    .for(var i=0;i<4;i++){
        lda stage+i*256,x
        sta palette+i*256,x
        lda palette+i*256,x
        and #15
        sta stage+i*256,x
    }
    lda #0
    sta box,x
    inx
    bne !palette-
    :digestImage()
    lda #$8f
    sta ack
    lda #$a6
    sta box
!verify:
    lda $dc01
    and #$10
    bne !+
    jmp basic
!:
    lda request
    cmp #$fe
    bne !verify-
    lda #0
    sta request
    lda #$a4
    sta box
    jmp keys
    .fill $1900-*,0
    .fill $19f8-*,0
    .fill 8,0  // per-launch token patched by Commander at CRT offset $1f48
}
.pseudopc $9f00 {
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
