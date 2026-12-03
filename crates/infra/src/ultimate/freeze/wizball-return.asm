// Shared final handoff for a live capture and a cold cartridge boot.
// The metadata precedes the executable; offsets refer to the $0100 copy.
.import source "wizball-clock.asm"
* = $0000
.byte <(gate+1), <(stack+1), <(regX+1), <(regY+1), <(regA+1), <(ddr+1), <(port+1), <(startClock+1)
.pseudopc $0100 {
    lda #$80
    sta $de00
ddr:
    lda #0
    sta $00
port:
    lda #0
    sta $01
gate:
    lda #0                      // live host releases after restoring borrowed pages
    beq aligned
    dex
    bne gate
    dey
    bne gate
    dec gate+1                  // continue autonomously if the connection is lost
    bne gate
aligned:
    lda $45cf                   // game RAM is visible with saved CPU mapping
    ora $b94b
    sta $d418
stack:
    ldx #0                      // NMI must use the saved stack even during alignment
    txs
    :awaitClockLine()
startClock:
    lda #0                       // live capture kept the original timer running
    beq enable
    sta $dd0e                    // cold boot starts the preloaded counter
enable:
    :enableClock()
    lda #1
    sta $d019
waitIRQ:
    lda $d019
    lsr
    bcc waitIRQ
regX:
    ldx #0
regY:
    ldy #0
regA:
    lda #0
    rti                         // the pending raster IRQ now enters the game normally
}
