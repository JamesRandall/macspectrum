10 REM Lander: written for MacSpectrum, and free to change
20 GO SUB 500
30 LET hi=0
40 REM ---- a new landing ----
50 BORDER 0: PAPER 0: INK 7: CLS
60 RANDOMIZE
70 FOR n=1 TO 60: PLOT INT (RND*255),60+INT (RND*100): NEXT n
80 LET pad=3+INT (RND*24): LET h=20
90 PLOT 0,h: FOR n=0 TO 31
100 LET t=8+INT (RND*30): IF n>=pad AND n<=pad+3 THEN LET t=16
110 DRAW INK 6;7,t-h: LET h=t: DRAW INK 6;n<31,0: NEXT n
120 PRINT AT 20,pad; INK 4; BRIGHT 1;"▀▀▀▀"
130 LET x=2+INT (RND*27): LET y=2: LET u=0: LET v=0: LET f=120
140 PRINT AT 0,0; INK 5;"FUEL      SPEED      BEST ";hi
150 REM ---- each move ----
160 LET i$=INKEY$: LET j=IN 31: IF j>31 THEN LET j=0
170 LET v=v+.06
180 IF f<=0 THEN GO TO 230
190 IF i$="q" OR i$=" " OR i$="7" OR j=8 OR j=16 THEN LET v=v-.16: LET f=f-2: BEEP .005,-20
200 IF i$="o" OR i$="5" OR j=2 THEN LET u=u-.1: LET f=f-1
210 IF i$="p" OR i$="8" OR j=1 THEN LET u=u+.1: LET f=f-1
220 IF f<0 THEN LET f=0
230 LET a=x+u: LET b=y+v
240 IF a<0 THEN LET a=0: LET u=0
250 IF a>31 THEN LET a=31: LET u=0
260 IF b<1 THEN LET b=1: LET v=0
270 PRINT AT 0,5;f;"  ";AT 0,16;INT (v*100+.5);"  "
280 IF INT a=INT x AND INT b=INT y THEN LET x=a: LET y=b: GO TO 160
290 PRINT AT INT y,INT x;" "
300 IF b>=19 AND a>=pad AND a<pad+4 THEN LET b=19: GO TO 400
310 IF b>=21 OR POINT (INT a*8+3,175-INT b*8-7)=1 AND b>15 THEN GO TO 450
320 LET x=a: LET y=b
330 PRINT AT INT y,INT x; INK 7; BRIGHT 1;"Ⓐ"
340 GO TO 160
400 REM ---- on the pad ----
410 PRINT AT 19,INT a; BRIGHT 1;"Ⓐ": IF v>.45 THEN GO TO 450
420 LET s=INT (f*5+(.5-v)*200): IF s>hi THEN LET hi=s
430 PRINT AT 8,8; INK 4; BRIGHT 1;"DOWN SAFELY: ";s: FOR n=0 TO 12 STEP 4: BEEP .1,n: NEXT n
440 GO TO 480
450 REM ---- or not ----
460 PRINT AT INT b-(b>=21),INT a; INK 2; BRIGHT 1; FLASH 1;"Ⓑ"
470 PRINT AT 8,10; INK 2; BRIGHT 1;"TOO HARD!": FOR n=10 TO -30 STEP -4: BEEP .02,n: NEXT n
480 PRINT AT 10,6; INK 5;"Any key to try again": PAUSE 25: PAUSE 0: GO TO 50
500 REM ---- the pictures ----
510 FOR n=0 TO 15: READ d: POKE USR "a"+n,d: NEXT n
520 DATA 24,60,102,102,126,90,153,195
530 DATA 145,82,0,195,24,90,137,36
540 BORDER 0: PAPER 0: INK 7: CLS
550 PRINT AT 5,12; INK 6; BRIGHT 1;"LANDER"
560 PRINT AT 9,4;"Land gently on the green pad.": PRINT AT 12,4;"Q or SPACE  engine"''TAB 4;"O and P     left and right"''TAB 4;"or a Kempston joystick"
570 PRINT AT 20,8; INK 5;"Press any key": PAUSE 0: RETURN
