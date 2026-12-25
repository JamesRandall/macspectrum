10 REM Round: Frere Jacques in three parts, on a 128's sound chip
20 REM Written for MacSpectrum, and free to change
30 BORDER 0: PAPER 0: INK 6: CLS
40 PRINT AT 8,8;"FRERE JACQUES"''TAB 4;"a round, in three parts"
50 LET a$="5CDECCDEC": LET b$="5EF7G5EF7G"
60 LET c$="3GAGF5EC3GAGF5EC": LET d$="5Cg7C5Cg7C"
70 LET r$="9&&"
80 LET t$=a$+b$+c$+d$
90 LET x$="T140V12O5N"+t$+t$
100 LET y$="V11O4N"+r$+t$+t$
110 LET z$="V10O3N"+r$+r$+t$+t$
120 PLAY x$,y$,z$
130 PRINT AT 20,6;"Again? Press any key": PAUSE 0: CLS : GO TO 40
