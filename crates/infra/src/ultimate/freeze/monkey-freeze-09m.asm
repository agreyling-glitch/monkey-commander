// Bank zero. Ultimax entry runs at $f200, ROML release at $9200.
// The 6510 wraps pushes within page one. Absolute indexed reads do not.
// Use a byte index throughout, including when an NMI interrupts waitPC.
gameEntry:
    // X = interrupted SP - 6. Check the interrupted PC and the X saved
    // by the NMI before trusting any bytes from a possible earlier record.
    inx
    inx
    inx
    inx
    inx
    lda $0100,x
    cmp #<waitPC
    bcc fresh
    cmp #<waitEnd
    bcs fresh
    inx
    lda $0100,x
    cmp #$81
    bne fresh
    inx
    lda $0100,x
    cmp #$a6
    bne fresh
    tsx
    inx
    inx
    txa
    clc
    adc #6
    cmp $0100,x
    bne fresh
    tax
    ldy #0
!match:
    inx
    lda $0100,x
    cmp $fef8,y
    bne fresh
    iny
    cpy #8
    bne !match-
    // X is now the last token byte. Re-publish the token only, preserving
    // the command that might already be pending.
    txs
    jmp settleAgain+$6000
fresh:
    lda $00
    pha
    lda $01
    pha
    lda #$37
    sta $01
    lda #$2f
    sta $00
    ldx #0
    ldy #0
!delay:
    dex
    bne !delay-
    dey
    bne !delay-
    :safeMap($40, gamePublish)
settleAgain:
    ldx #0
    ldy #0
!delay:
    dex
    bne !delay-
    dey
    bne !delay-
    :safeMap($40, gameRepeat)
gameRepeat:
    tya
    tax
    txs
    ldy #7
!copy:
    lda $9ef8,y
    pha
    dey
    bpl !copy-
    tsx
    dex
    dex
    txs
    inx
    inx
    jmp waitPC-$6000
gamePublish:
    tya
    tax
    jmp publish-$6000

// Keep the six instruction bytes contiguous for RTS, even at SP=$00.
// Y retains the real stack position while X selects temporary scratch.
.macro safeMap(mode, address) {
    tsx
    txa
    tay
    cpx #6
    bcs !ok+
    ldx #$ff
    txs
!ok:
    :remap(mode,address)
}

timerCheck:
    // Split CIA1 and VIC dispatcher. Do not run a stale raster IRQ
    // alongside a pending sample interrupt immediately after RTI.
    txa
    pha
    jmp checkRasterNmi
checkSplit:
    ldx #splitEnd-splitCode-1
!check:
    lda $0904,x
    cmp splitCode,x
    bne checkOneShot
    dex
    bpl !check-
    ldx #nmiEnd-nmiCode-1
!check:
    lda $0be6,x
    cmp nmiCode,x
    bne checkOneShot
    dex
    bpl !check-
    lda $dd0e
    cmp #1
    bne checkOneShot
    // The frame NMI resets the raster dispatcher. Preserve its latch,
    // force-load at PAL line 244 and let the old NMI stay asserted until
    // just before the next frame. Acknowledge it only on this profile.
!high:
    bit $d011
    bpl !high-
!align:
    bit $d011
    bmi !align-
    lda $d012
    cmp #244
    bne !align-
    lda #$11
    sta $dd0e
!high:
    bit $d011
    bpl !high-
!ready:
    bit $d011
    bmi !ready-
    lda $d012
    cmp #232
    bne !ready-
    lda #1
    sta $d019
    lda $dd0d
    jmp releaseGame
checkOneShot:
    // PAL four-step raster chain. Its one-shot measures one frame from
    // the line 252 IRQ. A long freeze leaves Timer B stopped at the latch.
    ldx #timerEnd-timerCode-1
!match:
    lda $04fb,x
    cmp timerCode,x
    bne releaseGame
    dex
    bpl !match-
    lda $dc0f
    cmp #8
    bne releaseGame
    lda $dc06
    cmp #7
    bne releaseGame
    lda $dc07
    cmp #$4d
    bne releaseGame
    lda $d01a
    and #15
    cmp #1
    bne releaseGame
    // The alternating 0/128 chain reloads at line 2, the four-step
    // chain just after 252. Align the one-shot with its next check.
    ldx #252
    lda $d016
    and #$3f
    cmp #8
    bne !edge+
    ldx #1
!edge:
    cpx $d012
    beq !edge-
!line:
    bit $d011
    bmi !line-
    cpx $d012
    bne !line-
    ldy #19
!phase:
    dey
    bne !phase-
    lda #$19
    sta $dc0f
    // If the 252 handler is next, skip the stale frame rather than
    // immediately meeting the same timer check with a full counter.
    lda $d016
    and #$10
    beq !clear+
    lda $2f
    bne !clear+
!wait:
    bit $d011
    bmi !wait-
    lda $d012
    cmp #108
    bcc !wait-
    cmp #200
    bcs !wait-
!clear:
    lda #1
    sta $d019
releaseGame:
    pla
    clc
    adc #8
    tax
    txs
    :safeMap($03, gameUnpark+$6000)
gameUnpark:
    tya
    tax
    txs
    pla
    sta $01
    pla
    sta $00
    tsx
    txa
    cpx #14
    bcs !fits+
    ldx #$ff
    txs
!fits:
    // Build a contiguous trampoline with the true circular pull position.
    tay
    .for(var i=13;i>=2;i--){
        lda gameStub+$6000+i
        pha
    }
    tya
    pha
    lda #$a2
    pha
    tsx
    lda #1
    pha
    txa
    pha
    rts
gameStub:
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
timerCode:
    .byte $ae,6,$dc,$ac,7,$dc,$a9,$19,$8d,$0f,$dc,$a5,$af,$f0,3,$c6,$af,$60
    .byte $8a,$30,3,$98,$f0,$f9,$a9,$0b,$8d,$11,$d0
timerEnd:
splitCode:
    .byte $2c,$0d,$dc,$10,$04,$58,$4c,$34,$09,$4c,$5f,$0a
    .byte $2c,$0d,$dc,$10,$04,$58,$4c,$34,$09,$4c,$e8,$0a
splitEnd:
nmiCode:
    .byte $2c,$0d,$dd,$30,$01,$40,$48,$a9,0,$8d,$2c,$d0
nmiEnd:

#import "wizball-clock.asm"
// The handler uses the sampled raster as an RTS address in zero page.
// Its timer must fire once per PAL frame, with D012 sampled at $1f.
checkRasterNmi:
    ldx #rasterEnd-rasterCode-1
!match:
    lda $7c66,x
    cmp rasterCode,x
    bne !skip+
    dex
    bpl !match-
    ldx #landingEnd-landing-1
!match:
    lda $1d,x
    cmp landing,x
    bne !skip+
    dex
    bpl !match-
    lda $dd0e
    cmp #1
    bne !skip+
    lda $dd0f
    cmp #1
    bne !skip+
    lda $d01a
    and #15
    cmp #1
    bne !skip+
    :prepareClock()
    :awaitClockLine()
    lda #1
    sta $dd0e
    :enableClock()
    lda #1
    sta $d019
    jmp releaseGame
!skip:
    jmp checkSplit
rasterCode:
    .byte $48,$ad,$0d,$dd,$29,1,$f0,8,$a9,0,$48,$ad,$12,$d0,$48,$60,$68,$40
    .byte $48,$ad,$19,$d0,$29,1,$f0,$f8,$8d,$19,$d0
rasterEnd:
landing:
    .byte $a9,$35,$85,$4b,$85,$29,$85,$8f,$85,$00,$68,$40
landingEnd:
