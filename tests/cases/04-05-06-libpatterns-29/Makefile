$(shell mkdir -p dd ee; touch dd/libx.a ee/libx.so ee/liby.a dd/liby.so)
.LIBPATTERNS = lib%.a lib%.so
VPATH = ee
x: -lx ; @echo $^
