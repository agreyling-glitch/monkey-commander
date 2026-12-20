// Monkey Freeze 0.8. Type 1, bank zero freeze vector, temporary RAM transfer engine.
// Kick Assembler -binfile. Launcher patches mode at $9ef7 and token at $9ef8.
.encoding "ascii"
* = 0 "CRT"
.text "C64 CARTRIDGE   "
.byte 0,0,0,$40, 1,0, 0,1, 0,1
.fill 6,0
#if GAME
.text "MONKEY FREEZE 0.9"
#else
.text "MONKEY FREEZE 0.8"
#endif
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
#if GAME
    // Proof of this boot for the host loader. Leave the cartridge
    // dormant and let KERNAL initialise BASIC and its normal vectors.
    ldx #7
!mark:
    lda $9ef8,x
    sta $cff0,x
    dex
    bpl !mark-
    jmp !basic+
#endif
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
#if GAME
    jmp gameEntry+$6000
    .fill $e150-*,$ff
#else
    cpx #232
    bcs normalEntry
    jmp checkRepeat
normalEntry:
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
    // Allow switch bounce to settle before changing the mapping.
    ldx #0
    ldy #0
!settle:
    dex
    bne !settle-
    dey
    bne !settle-
    // Release the Ultimate freeze override after debounce. Without
    // bit 6 the VIC still sees Ultimax instead of character ROM.
    :remap($40, publish-$6000)
#endif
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
#if GAME
    inx
    inx
#endif
waitPC:
#if GAME
    lda $0100,x
#else
    lda $0102,x
#endif
    cmp #$70
    bne !+
    jmp install-$6000
!:
    cmp #$5a
#if GAME
    beq waitEnd
    cmp #$5b
    beq restoreTimerB
    cmp #$5c
    bne waitPC
    // Acknowledge the expired one-shot only on an identified timer resume.
    // Keep the live mask intact. A restored image has CIA2 disabled until now.
    lda $dd0d
    jmp waitEnd-$6000
restoreTimerB:
    lda $dd0d
    lda #$8a
    sta $dd0d
#else
    bne waitPC
#endif
waitEnd:
#if GAME
    jmp timerCheck
#else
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
#endif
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
#if GAME
    inx
    inx
    lda #$71
    sta $0100,x
    jmp waitPC-$6000
#else
    lda #$71
    sta $0102,x
    jmp waitPC-$6000
// A repeated freeze during waitPC pushes six bytes below the
// original mailbox. Match the ROML PC, saved X, marker and session
// before reusing the original record. Never guess between records.
checkRepeat:
    lda $0106,x
    cmp #>(waitPC-$6000)
    bne notRepeat
    lda $0105,x
    cmp #<waitPC
    bcc notRepeat
    cmp #<waitEnd
    bcs notRepeat
    txa
    clc
    adc #6
    cmp $0102,x
    bne notRepeat
    lda $0107,x
    cmp #$a6
    bne notRepeat
    .for(var i=0;i<8;i++){
        lda $0109+i,x
        cmp $fef8+i
        bne notRepeat
    }
    jmp repeat
notRepeat:
    jmp normalEntry
repeat:
    txa
    clc
    adc #16
    tax
    txs
    // Borrow the eight token bytes for the mapping stub. Leave
    // the original CPU state and any pending host command intact.
    // Let a held switch settle before releasing the override again.
    ldy #0
!repeatDelay:
    dex
    bne !repeatDelay-
    dey
    bne !repeatDelay-
    :remap($40, rejoin-$6000)
rejoin:
    txs
    ldy #7
!id:
    lda $9ef8,y
    pha
    dey
    bpl !id-
    tsx
    dex
    dex
    txs
    jmp waitPC-$6000
#endif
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
    cmp #$41
    beq runChips
    cmp #$51
    bne !+
runChips:
    lda #0
    sta $de00
    jmp chips
leaveChips:
    lda #2
    sta $de00
    jmp done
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
// Bank zero ROML. No stack accesses. $1000 holds a fixed hardware record.
// Skip collision latches, light pen, IRQ status, ICR and TOD reads.
.pseudopc $8500 {
chips:
    lda cmd
    cmp #$51
    beq apply
    jmp sample
apply:
    lda #0
    sta $d01a
    // Change only the VIC bank output bits. Preserve serial bus lines.
    lda $1063
    and #3
    cmp #3
    bne !skip+
    lda $dd02
    and #3
    cmp #3
    bne !skip+
    lda $1062
    eor $dd00
    and #3
    eor $dd00
    sta $dd00
!skip:
    .for(var i=0;i<47;i++){
        .if(i!=17 && i!=18 && i!=19 && i!=20 && i!=25 && i!=26 && i!=30 && i!=31){
            lda $1000+i
            sta $d000+i
        }
    }
    lda $102f
    and #1
    beq !+
    lda $1012
    sta $d012
    lda $1011
    sta $d011
!:
    // The two mask operations use stored masks, never a destructive ICR read.
    lda $102f
    and #2
    beq !+
    lda #$7f
    sta $dc0d
!:
    lda $102f
    and #4
    beq !+
    lda #$7f
    sta $dd0d
!:
    .for(var i=0;i<4;i++){
        .var base=$dc00+floor(i/2)*256
        .var ctrl=base+14+mod(i,2)
        .var timer=base+4+2*mod(i,2)
        lda $1078
        and #(1<<i)
        beq !skip+
        lda ctrl
        and #$fe
        sta ctrl
        lda $1064+i*3
        sta timer
        lda $1065+i*3
        sta timer+1
        lda $1066+i*3
        ora #$10
        sta ctrl
        and #1
        beq !skip+
        lda $1070+i*2
        sta timer
        lda $1071+i*2
        sta timer+1
!skip:
    }
    lda $102f
    and #2
    beq !+
    lda $1079
    ora #$80
    sta $dc0d
!:
    // Restore observed SID settings, voice controls and volume last.
    .for(var pass=0;pass<2;pass++){
        .for(var i=0;i<25;i++){
            .var control=(i==4 || i==11 || i==18 || i==24)
            .if((pass==1)==control){
                lda $1049+i
                beq !+
                lda $1030+i
                sta $d400+i
!:
            }
        }
    }
    lda $101a
    sta $d01a
sample:
    .for(var i=0;i<47;i++){
        .if(i!=18 && i!=19 && i!=20 && i!=25 && i!=30 && i!=31){
            lda $d000+i
            .if(i==17){and #$7f}
            .if(i>=32 || i==26){and #15}
            sta $1000+i
        }
    }
    lda $dd00
    and #3
    sta $1062
    lda $dd02
    and #3
    sta $1063
    .for(var i=0;i<4;i++){
        .var base=$dc00+floor(i/2)*256
        .var timer=base+4+2*mod(i,2)
        lda timer
        sta $1064+i*3
        lda timer+1
        sta $1065+i*3
        lda base+14+mod(i,2)
        sta $1066+i*3
    }
    lda #$a8
    sta $107f
    jmp leaveChips
    .fill $9000-*,$ff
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
    jsr initChips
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
    jsr cycle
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
    .fill $c101-*,0
lines:
    .text "          MONKEY FREEZE  0.8            "
    .text "        INDEPENDENT RASTER TEST         "
    .text "            IRQ FRAME   0000            "
digits: .text "0123456789ABCDEF"
// Program-side SID shadow permits a deterministic test without debug traffic.
// A short, low-volume triangle sounds when the background changes.
initChips:
    lda #0
    sta $dc0e
    sta $dc0f
    sta $dd0e
    sta $dd0f
    ldx #24
!:
    sta $d400,x
    sta $c200,x
    dex
    bpl !-
    lda #$32
    sta $d406
    sta $c206
    lda #4
    sta $d418
    sta $c218

    rts
cycle:
    lda $c1fe
    and #$7f
    beq !change+
    cmp #5
    bne !end+
    lda #$10
    sta $d404
    sta $c204
!end:
    rts
!change:
    lda $d021
    clc
    adc #1
    and #7
    sta $d021
    asl
    adc #12
    sta $dc04
    sta $dc05
    sta $d401
    sta $c201
    lda #$11
    sta $d404
    sta $c204
    rts

    .fill $c200-*,0
}
.pseudopc $9200 {
#if GAME
#import "monkey-freeze-09m.asm"
#endif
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
