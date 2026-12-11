$(shell mkdir -p dd ee; touch dd/libx.a ee/libx.so ee/liby.a dd/liby.so)
vpath lib%.so ee
x: -lx -ly ; @echo $^ | sed 's,/usr/lib\|/lib,SYS,'
