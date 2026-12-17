// Phase 4C. Kick Assembler -binfile, load at $4000, SYS16384.
// Test harness only: writes 32 bytes at expansion offset $014300.
// $4600 mode (0 REU, 1 GeoRAM), $4601 command, $4602 ack.
// The PAL KERNAL IRQ entry has pushed Y,X,A,P,PCL,PCH at SP+1..6.
// The entire mutable payload and captured CPU frame fit in the $4400 page.
* = $4000
.label tick = $4400
.label frame = $4440
.label stack = $4446
.label copy = $4500
.label mode = $4600
.label cmd = $4601
.label ack = $4602
.label last = $4603
.label marker = $04f0
    sei
    cld
    ldx #0
clear:
    lda #32
    sta $0400,x
    sta $0500,x
    sta $0600,x
    sta $0700,x
    lda #1
    sta $d800,x
    sta $d900,x
    sta $da00,x
    sta $db00,x
    txa
    eor #$a5
    sta tick,x
    inx
    bne clear
    lda #0
    sta tick
    sta tick+1
    sta last
    sta cmd
    sta ack
    lda mode
    sta tick+2
    ldx #0
title:
    lda caption,x
    sta $0428,x
    inx
    cpx #captionEnd-caption
    bne title
    lda #<irq
    sta $0314
    lda #>irq
    sta $0315
    lda #$12
    ldx #0
    ldy #$56
    sec
    cli
idle:
    jmp idle

irq:
    cld
    lda $dc0d
    lda cmd
    cmp #4
    beq stop
    cmp #1
    beq park
    jmp advance
stop:
    lda #$31
    sta $0314
    lda #$ea
    sta $0315
    tsx
    lda #<finish
    sta $0105,x
    lda #>finish
    sta $0106,x
    jmp exit
finish:
    lda #4
    sta ack
    rts

park:
    tsx
    stx stack
    ldy #0
save:
    lda $0101,x
    sta frame,y
    inx
    iny
    cpy #6
    bne save
    lda #7
    sta $d020
    lda #1
    sta ack
wait:
    lda cmd
    cmp #1
    beq wait
    cmp #4
    beq stop
    cmp #5
    bne normal
    jmp hidden
normal:
    cmp #2
    bne release
    // Read through real C64 I/O before allowing any further tick writes.
    jsr fetch
    ldx #31
check:
    lda copy,x
    cmp tick,x
    bne mismatch
    dex
    bpl check
    tsx
    cpx stack
    bne mismatch
    ldy #0
restore:
    lda frame,y
    sta $0101,x
    inx
    iny
    cpy #6
    bne restore
    jsr draw
    lda #$0f
    sta $0428+26
    sta $4604
    lda #$0b
    sta $0428+27
    // Return through the restored frame. Park again on the next IRQ.
    lda #1
    sta cmd
    lda #2
    sta ack
    jmp exit
mismatch:
    lda #2
    sta $d020
    lda #$ff
    sta ack
failed:
    lda cmd
    cmp #4
    bne failed
    jmp stop
release:
    lda #0
    sta ack
    lda #5
    sta $d020
advance:
    lda cmd
    cmp #3
    bne count
    lda #1
    sta cmd
count:
    inc tick
    bne pattern
    inc tick+1
pattern:
    ldx #31
loop:
    txa
    eor tick
    eor tick+1
    eor #$a5
    sta tick,x
    dex
    cpx #2
    bne loop
    jsr store
    jsr draw
    tsx
    lda tick
    sta $0102,x
exit:
    pla
    tay
    pla
    tax
    pla
    rti

draw:
    ldx last
    lda #32
    sta marker,x
    lda tick
    and #31
    tax
    stx last
    lda #42
    sta marker,x
    lda tick+1
    jsr hex
    stx $0478
    sty $0479
    lda tick
    jsr hex
    stx $047a
    sty $047b
    rts
hex:
    pha
    and #15
    tax
    ldy digits,x
    pla
    lsr
    lsr
    lsr
    lsr
    tax
    lda digits,x
    tax
    rts
digits:
    .byte 48,49,50,51,52,53,54,55,56,57,1,2,3,4,5,6
caption:
    .encoding "screencode_upper"
    .text "MONKEY COMMANDER  4C"
captionEnd:

geo:
    lda #5
    sta $dfff
    lda #3
    sta $dffe
    ldx #31
    rts
fetch:
    lda mode
    beq reuRead
    jsr geo
readLoop:
    lda $de00,x
    sta copy,x
    dex
    bpl readLoop
    rts
reuRead:
    ldx #>copy
    ldy #$91
    jmp transfer
store:
    lda mode
    beq reuWrite
    jsr geo
writeLoop:
    lda tick,x
    sta $de00,x
    dex
    bpl writeLoop
    rts
reuWrite:
    ldx #>tick
    ldy #$90
transfer:
    lda #0
    sta $df02
    stx $df03
    sta $df04
    sta $df08
    sta $df09
    sta $df0a
    lda #$43
    sta $df05
    lda #1
    sta $df06
    lda #32
    sta $df07
    sty $df01
    rts

// Phase 4D: while parked, expose RAM beneath BASIC, I/O and KERNAL.
// Only the test fixture uses this diagnostic command. Revert the modified
// operands so the host can compare the full image after a cold restore.
hidden:
    lda $00
    sta $4606
    lda $01
    sta $4607
    lda $4605
    sta from+2
    lda #$30
    sta $01
    ldy #16
    ldx #0
from:
    lda $a000,x
into:
    sta $8000,x
    inx
    bne from
    inc from+2
    inc into+2
    dey
    bne from
    lda $4607
    sta $01
    lda #$a0
    sta from+2
    lda #$80
    sta into+2
    lda #1
    sta cmd
    jmp wait
