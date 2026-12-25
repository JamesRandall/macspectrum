100 REMark Garden: plants drawn by a turtle, each out of smaller ones
110 REMark Written for MacSpectrum, and free to change
120 MODE 8
130 WINDOW 512,256,0,0: PAPER 0: CLS
140 SCALE 100,-80,0
150 REPeat garden
160   PAPER 0: CLS
170   INK 4: FILL 1: LINE -80,0 TO 90,0 TO 90,6 TO -80,6 TO -80,0: FILL 0
180   FOR plant=1 TO 5
190     x=-92+plant*30: y=6
200     grow x,y,90+RND(-8 TO 8),RND(12 TO 17),6
210   END FOR plant
220   INK 7: CSIZE 1,0: AT 0,0: PRINT "Any key for another"
230   k$=INKEY$(#1,500)
240 END REPeat garden
250 DEFine PROCedure grow(px,py,angle,size,depth)
260   LOCal qx,qy
270   qx=px+size*COS(RAD(angle)): qy=py+size*SIN(RAD(angle))
280   SELect ON depth
290     =1: INK RND(2 TO 3)
300     =2,3: INK 4
310     =REMAINDER : INK 6
320   END SELect
330   LINE px,py TO qx,qy
340   IF depth=1: RETurn
350   grow qx,qy,angle+RND(12 TO 35),size*.74,depth-1
360   grow qx,qy,angle-RND(12 TO 35),size*.74,depth-1
370 END DEFine grow
