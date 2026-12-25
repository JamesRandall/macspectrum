10 REM Harmonograph: two pendulums and a pen
20 REM Written for MacSpectrum, and free to change
30 BORDER 1: PAPER 1: INK 7: BRIGHT 1: CLS
40 RANDOMIZE
50 LET a=1+INT (RND*4): LET b=1+INT (RND*4): LET p=RND*PI: LET k=.985+RND*.01
60 INK 4+INT (RND*4): CLS
70 LET r=1: LET t=0
80 LET x=INT (127+120*r*SIN (a*t+p)): LET y=INT (87+84*r*SIN (b*t)): PLOT x,y
90 LET t=t+PI/24/((a>b)*a+(a<=b)*b)*2: LET r=r*(1-(1-k)/4)
100 LET u=INT (127+120*r*SIN (a*t+p)): LET v=INT (87+84*r*SIN (b*t))
110 DRAW u-x,v-y: LET x=u: LET y=v
120 IF INKEY$<>"" THEN GO TO 40
130 IF r>.15 THEN GO TO 90
140 PRINT #0; INK 7;"  ";a;" swings to ";b;". Any key: another"
150 PAUSE 250: GO TO 40
