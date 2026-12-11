$(info [$(let a,1 2 3,$a)])
$(info [$(let a b c,1,[$a][$b][$c])])
$(info [$(let a,,[$a])])
$(info [$(let a b,x y z w,[$a][$b])])
$(info [$(let  a  b ,  x  y  z  ,[$a][$b])])
$(info [$(let a,$(let a,1 2,$a),$a)])
x = out
$(info [$(let x,in,$(x))][$x])
$(info [$(let x y,$x,$x$y)])
