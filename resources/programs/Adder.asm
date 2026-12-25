; Adder: a game for the ZX Spectrum, 48K or 128.
; Written for MacSpectrum, and free to use and change.
;
; Steer with Q, A, O and P, the cursor keys, or a Kempston joystick.
; Eat the apples. Don't bite the wall, or yourself.
;
; Everything on the board is a coloured square: only the attributes change,
; so they're also the map. To see what's in the way, look at its colour.

ATTRS   equ $5800
GREEN   equ %00100000           ; green
WALL    equ %00001000           ; blue
BODY    equ %01110000           ; bright yellow
HEAD    equ %01111000           ; bright white
FRUIT   equ %01010000           ; bright red

        org $8000

start:  ld a,2
        call $1601              ; print on the main screen
        xor a
        out ($fe),a
        ld (best),a
        ld a,7
        ld ($5c48),a            ; BORDCR: the ROM's beeps leave the border black
        xor a
        ld (best+1),a

title:  call board
        ld de,words
        ld bc,words_end-words
        call $203c              ; the ROM prints a string
        call wait_key

; ---- A new game ----
game:   call board
        ld hl,0
        ld (score),hl
        ld a,8
        ld (delay),a
        ld hl,1
        ld (step),hl            ; to the right
        ld a,4
        ld (grow),a
        ld hl,trail             ; the trail's a ring of 1K: where each piece is
        ld (front),hl
        ld (back),hl
        ld de,ATTRS+11*32+8
        ld (hl),e
        inc hl
        ld (hl),d
        ld a,HEAD
        ld (de),a
        call apple
        call show_score

; ---- Each move ----
move:   ld a,(delay)
        ld b,a
pause:  push bc
        halt
        call steer
        pop bc
        djnz pause

        ld hl,(step)
        ld (going),hl
        ld hl,(front)
        ld e,(hl)
        inc hl
        ld d,(hl)               ; DE: where the head is
        ld a,BODY
        ld (de),a
        ld hl,(going)
        add hl,de
        ex de,hl                ; DE: where it's going
        ld a,(de)
        ld c,a                  ; and what's there
        cp GREEN
        jr z,clear
        cp FRUIT
        jp nz,crash
clear:  ld hl,(front)
        call next
        ld (front),hl
        ld (hl),e
        inc hl
        ld (hl),d
        ld a,HEAD
        ld (de),a
        ld a,c
        cp FRUIT
        jr z,eat

        ld a,(grow)
        or a
        jr z,shrink
        dec a
        ld (grow),a
        jr move
shrink: ld hl,(back)            ; the tail moves up
        ld e,(hl)
        inc hl
        ld d,(hl)
        dec hl
        call next
        ld (back),hl
        ld a,GREEN
        ld (de),a
        jr move

eat:    ld hl,grow
        ld a,(hl)
        add a,3
        ld (hl),a
        ld hl,(score)
        ld de,10
        add hl,de
        ld (score),hl
        ld a,l                  ; a little faster every 80 or so
        and $4f
        jr nz,same
        ld a,(delay)
        cp 3
        jr c,same
        dec a
        ld (delay),a
same:   call show_score
        call apple
        ld hl,200               ; a chirp
        ld de,20
        call $03b5
        di
        ei
        jp move

crash:  ld b,24                 ; a crunch
buzz:   push bc
        ld a,b
        and 7
        out ($fe),a
        ld h,0
        ld a,r
        ld l,a
        inc h
        ld de,3
        call $03b5
        pop bc
        djnz buzz
        xor a
        out ($fe),a
        ld hl,(score)
        ld de,(best)
        or a
        sbc hl,de
        jr c,over
        ld hl,(score)
        ld (best),hl
over:   call show_score
        ld de,ended
        ld bc,ended_end-ended
        call $203c
        ld b,25
rest:   halt
        djnz rest
        call wait_key
        jp game

; The next place in the ring after HL.
next:   inc hl
        inc hl
        ld a,h
        and 3
        or trail/256
        ld h,a
        ret

; An apple on some grass.
apple:  ld hl,(seed)            ; a shift register: any order but by design
        ld b,16
shift:  add hl,hl
        jr nc,no_tap
        ld a,l
        xor $2d
        ld l,a
no_tap: djnz shift
        ld a,r
        xor l
        ld l,a
        ld (seed),hl
        ld a,h
        and 3
        cp 3
        jr z,apple              ; past the end of the screen
        or ATTRS/256
        ld h,a
        ld a,(hl)
        cp GREEN
        jr nz,apple
        ld (hl),FRUIT
        ret

; Look at the keys and the joystick. It can't turn back on itself.
steer:  ld a,$fb
        in a,($fe)
        rra
        jr nc,up                ; Q
        ld a,$fd
        in a,($fe)
        rra
        jr nc,down              ; A
        ld a,$df
        in a,($fe)
        rra
        jr nc,right             ; P
        rra
        jr nc,left              ; O
        ld a,$f7
        in a,($fe)
        bit 4,a
        jr z,left               ; 5
        ld a,$ef
        in a,($fe)
        bit 4,a
        jr z,down               ; 6
        bit 3,a
        jr z,up                 ; 7
        bit 2,a
        jr z,right              ; 8
        in a,($1f)
        cp 32
        ret nc                  ; no joystick there
        rra
        jr c,right
        rra
        jr c,left
        rra
        jr c,down
        rra
        ret nc
up:     ld de,-32
        jr turn
down:   ld de,32
        jr turn
left:   ld de,-1
        jr turn
right:  ld de,1
turn:   ld hl,(going)
        add hl,de
        ld a,h
        or l
        ret z
        ld (step),de
        ret

; Wait for a key or the fire button.
wait_key:
        xor a
        in a,($fe)
        cpl
        and 31
        jr nz,wait_key
until:  ld hl,seed
        inc (hl)
        in a,($1f)
        cp 32
        jr nc,no_joy
        bit 4,a
        ret nz
no_joy: xor a
        in a,($fe)
        cpl
        and 31
        jr z,until
        ret

; Grass, with a wall round it, and a line for the score.
board:  ld hl,$4000
        ld de,$4001
        ld bc,6143
        ld (hl),0
        ldir
        ld hl,ATTRS
        ld de,ATTRS+1
        ld bc,31
        ld (hl),7
        ldir
        inc hl
        inc de
        ld bc,735
        ld (hl),WALL
        ldir
        ld hl,ATTRS+2*32+1
        ld c,21
grass:  ld b,30
square: ld (hl),GREEN
        inc hl
        djnz square
        inc hl
        inc hl
        dec c
        jr nz,grass
        ret

show_score:
        ld de,scored
        ld bc,scored_end-scored
        call $203c
        ld bc,(score)
        call $2d2b              ; the ROM's numbers
        call $2de3
        ld de,topped
        ld bc,topped_end-topped
        call $203c
        ld bc,(best)
        call $2d2b
        jp $2de3

words:  db 22,6,13,16,0,17,4,"ADDER"
        db 22,10,7,"Q A O P, cursors or"
        db 22,12,7,"a Kempston joystick"
        db 22,16,9,"Press any key"
words_end:
ended:  db 22,10,11,16,7,17,2,19,1," CRUNCH! ",22,12,8,16,0,17,4,19,0,"Any key: again"
ended_end:
scored: db 22,0,1,16,6,17,0,19,1,"SCORE "
scored_end:
topped: db 22,0,20,16,5,"BEST "
topped_end:

seed:   dw $1982
score:  dw 0
best:   dw 0
delay:  db 0
grow:   db 0
step:   dw 1
going:  dw 1
front:  dw 0
back:   dw 0

        align 1024
trail:  ds 1024
        run start
