$(shell touch -d 2020-01-01 x; echo "z: ;" > inc.mk; touch -d 2019-01-01 inc.mk)
all: ; @echo all
include inc.mk
inc.mk: x ; @echo r
