; Something for the agents' and editors' tests to debug: counts, and shows the bits on the screen.
        org $8000
start:  ld b,0
        ld hl,$4000
loop:   call mark
        inc b
        halt
        jr loop
mark:   ld a,b
        ld (hl),a
        ld (count),a
        ret
count:  db 0
