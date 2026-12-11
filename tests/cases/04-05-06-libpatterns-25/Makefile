$(shell mkdir -p dd ee; touch dd/libx.a ee/libx.so ee/liby.a dd/liby.so)
vpath lib%.a dd
vpath lib%.so ee
VPATH = ee
x: -lx ; @echo $^
