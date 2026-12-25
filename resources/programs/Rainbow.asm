; Rainbow: bars of colour in the border of a 48K Spectrum.
; Written for MacSpectrum, and free to use and change.
;
; The border has one colour, but the picture's drawn a line at a time, and
; each line takes 224 T states. So change it once a line, exactly, and there
; are as many colours as there are lines. Try it with the debugger's view of
; the beam, or change a NOP and watch the bars lean over.

        org $8000

start:  call $0d6b              ; clear the screen
        ld a,2
        call $1601
        ld de,words
        ld bc,words_end-words
        call $203c

frame:  halt                    ; the top of the picture
        ld hl,phase
        inc (hl)
        ld a,(hl)
        ld l,a                  ; where the bars have got to
        ld h,wave/256
        ld e,(hl)
        ld d,bars/256

        ld bc,275               ; down to the first line you can see
wait:   dec bc
        ld a,b
        or c
        jr nz,wait
        ld b,7                  ; and along to where the beam's flying back
along:  djnz along

        ld b,0                  ; 256 lines, each...
line:   ld a,(de)               ; 7
        out ($fe),a             ; 11
        inc e                   ; 4
        ld a,11                 ; 7
delay:  dec a                   ; 11 of 4 and 12, less 5: 171
        jr nz,delay
        ld a,(hl)               ; 7
        nop                     ; 4
        djnz line               ; 13: 224 in all
        ld a,0
        out ($fe),a

        ld a,$7f                ; SPACE goes back to BASIC
        in a,($fe)
        rra
        jr c,frame
        ret

words:  db 22,9,8,"One border colour",22,11,8,"at a time.",22,14,8,"SPACE stops it"
words_end:
phase:  db 0

        align 256
bars:   repeat 8
        db 0,0,1,1,1,1,3,3,3,5,5,5,7,7,7,7
        db 7,7,6,6,6,6,4,4,4,2,2,2,2,0,0,0
        rend
        align 256
; How far down to start: up and down, slowing at the ends.
wave:
        db 56,57,59,60,61,62,64,65,66,67,69,70,71,72,74,75
        db 76,77,78,79,81,82,83,84,85,86,87,88,89,90,91,92
        db 93,94,95,95,96,97,98,99,99,100,101,101,102,102,103,104
        db 104,105,105,105,106,106,106,107,107,107,107,108,108,108,108,108
        db 108,108,108,108,108,108,107,107,107,107,106,106,106,105,105,105
        db 104,104,103,102,102,101,101,100,99,99,98,97,96,95,95,94
        db 93,92,91,90,89,88,87,86,85,84,83,82,81,79,78,77
        db 76,75,74,72,71,70,69,67,66,65,64,62,61,60,59,57
        db 56,55,53,52,51,50,48,47,46,45,43,42,41,40,38,37
        db 36,35,34,33,31,30,29,28,27,26,25,24,23,22,21,20
        db 19,18,17,17,16,15,14,13,13,12,11,11,10,10,9,8
        db 8,7,7,7,6,6,6,5,5,5,5,4,4,4,4,4
        db 4,4,4,4,4,4,5,5,5,5,6,6,6,7,7,7
        db 8,8,9,10,10,11,11,12,13,13,14,15,16,17,17,18
        db 19,20,21,22,23,24,25,26,27,28,29,30,31,33,34,35
        db 36,37,38,40,41,42,43,45,46,47,48,50,51,52,53,55
        run start
