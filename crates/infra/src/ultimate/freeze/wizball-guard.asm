// Temporary NMI handler while the host copies the capture workspace by DMA.
// DMA can defer the CPU past Wizball's normal raster read. Dispatch through
// the game's own zero-page routine at the measured PAL line for this interval.
* = $ff40
    pha
    lda $dd0d
    and #1
    beq done
    dec ticks
    bne dispatch
    lda #$66
    sta $fffa
    lda #$7c
    sta $fffb                  // recover the original NMI if the host disappears
dispatch:
    lda #0
    pha
    lda #$1f
    pha
    rts
done:
    pla
    rti
ticks:
    .byte 200
