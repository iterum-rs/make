X = 1
undefine X
$(info [$(X)] $(origin X) $(flavor X))
Y = 1
Z = 2
undefine Y Z
$(info [$(Y)$(Z)])
undefine NOPE
override P = 1
undefine P
$(info [$(P)])
override undefine P
$(info [$(P)])
all:;@:
