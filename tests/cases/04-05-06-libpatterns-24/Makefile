$(shell mkdir -p dd ee; touch dd/libx.a ee/libx.so ee/liby.a dd/liby.so)
vpath lib%.so ee
vpath lib%.a dd
x: -lx ; @echo $^
