// Cartridge-free PAL KERNAL restore. Kick Assembler 5.25 -binfile.
// SYS49152 at fresh BASIC. No dependence on cartridge banking, zero page
// (except the 6510 port), stack or subroutines while DMA replaces RAM.
.import source "wizball-clock.asm"
* = $c000
.label cmd = $c2ff
.label vic = $c200
.label cia = $c240
.label cpu = $c260
    sei
    cld
    lda #$7f
    sta $dc0d
    sta $dd0d
    lda $dc0d
    lda $dd0d
    lda #0
    sta $d01a
    sta $d011
    sta $dc0e
    sta $dc0f
    sta $dd0e
    sta $dd0f
ready:
    lda #$80
    sta cmd
poll:
    lda cmd
    cmp #$80
    beq poll
    cmp #$ff
    bne checkColour
    jmp finish
checkColour:
    cmp #$01
    bne checkGeo
    jmp colour
checkGeo:
    cmp #3
    bne checkReu
    lda $c271
    sta $dfff
    lda $c270
    sta $dffe
    ldx #0
window:
    lda $de00,x
    sta $8000,x
    inx
    bne window
    jmp ready
checkReu:
    cmp #2
    bne hidden
    // Restore idle REU registers. Mask execute independently of host validation.
    ldx #9
restoreReu:
    lda $c270,x
    sta $df01,x
    dex
    bne restoreReu
    lda $c270
    and #$7f
    sta $df01
    ldx #9
echoReu:
    lda $df01,x
    sta $c280,x
    dex
    bpl echoReu
    jmp ready
hidden:
    // Host supplies 4 KiB through $8000. Read back the actual hidden RAM
    // into a different buffer to verify the write before the final handoff.
    sta dest+2
    sta verify+2
    lda #$80
    sta source+2
    lda #$90
    sta echo+2
    lda #$30
    sta $01
    ldx #0
    ldy #16
next:
source:
    lda $8000,x
dest:
    sta $a000,x
verify:
    lda $a000,x
echo:
    sta $9000,x
    inx
    bne next
    inc source+2
    inc dest+2
    inc verify+2
    inc echo+2
    dey
    bne next
    lda #$37
    sta $01
    jmp ready
colour:
    ldx #0
paint:
    .for (var i=0; i<4; i++) {
        lda $8000+i*$100,x
        sta $d800+i*$100,x
    }
    inx
    bne paint
    jmp ready
finish:
    ldx #7
ports:
    lda cia,x
    sta $dc00,x
    lda cia+16,x
    sta $dd00,x
    dex
    bpl ports
    ldx #3
clock:
    lda cia+8,x
    sta $dc08,x
    dex
    bpl clock
    ldx #$2e
display:
    cpx #$19
    beq skip
    cpx #$1a
    beq skip
    lda vic,x
    sta $d000,x
skip:
    dex
    bpl display
    lda #15
    sta $d019
    lda $c266
    cmp #2
    bne kernal
    jmp wizball
kernal:
    lda #15
    sta $d418
    // Restore Timer A last. The counter and Frogger use a standard
    // KERNAL interrupt frame, with the saved SP below Y,X,A,P,PC.
    ldx cpu+3
    txs
    lda cpu+4
    sta setDdr+1
    lda cpu+5
    sta setPort+1
    // Frogger has a verified idle workspace. Preserve all of page one
    // and move the handoff to the end of the workspace instead.
    lda $c266
    beq stackTail
    lda #$c2
    sta signal+2
    sta handshake+2
    sta destination+2
    sta jumpTail+2
    lda #$e0
    sta signal+1
    sta handshake+1
    lda #$e1
    sta destination+1
    sta jumpTail+1
stackTail:
    ldx #0
install:
    lda tail,x
destination:
    sta $0101,x
    inx
    cpx #end-tail
    bne install
    lda cia+15
    sta $dc0f
    lda cia+30
    sta $dd0e
    lda cia+31
    sta $dd0f
    lda cia+14
    sta $dc0e
jumpTail:
    jmp $0101
tail:
    lda #$a5
signal:
    sta $0100
handshake:
    lda $0100
    cmp #$5a
    bne handshake
    lda $dc0d
    lda #$81
    sta $dc0d
setDdr:
    lda #0
    sta $00
setPort:
    lda #0
    sta $01
    jmp $ea81
end:
.assert "tail must fit below live stack", end-tail <= 31, true
wizball:
    lda cia+15
    sta $dc0f
    lda cia+31
    sta $dd0f
    lda cia+14
    sta $dc0e
    lda vic+$1a
    sta $d01a
    :prepareClock()
    // Host has staged the cold Wizball return at $0100. Wait outside
    // $C000 while the host replaces this loader with the game's RAM.
    ldx #0
copyWait:
    lda wizWait,x
    sta $0160,x
    inx
    cpx #wizEnd-wizWait
    bne copyWait
    jmp $0160
wizWait:
    lda #$a5
    sta $0100
waitHost:
    lda $0100
    cmp #$5a
    bne waitHost
    jmp $0105                 // skip the Magic Desk write to $DE00
wizEnd:
.assert "Wizball wait overlaps stack", wizEnd-wizWait <= 16, true
.assert "register block overlap", wizEnd <= vic, true
