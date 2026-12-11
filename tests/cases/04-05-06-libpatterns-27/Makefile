$(shell mkdir -p dd ee; touch dd/libx.a ee/libx.so ee/liby.a dd/liby.so)
VPATH = dd
vpath lib%.so ee
x: -lx ; @echo $^
