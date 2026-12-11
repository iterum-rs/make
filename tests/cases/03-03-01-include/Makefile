A=1
include a.mk
-include nonexist.mk
sinclude nonexist2.mk
include b.mk c.mk
$(info list=$(MAKEFILE_LIST))
include $(wildcard inc/*.mk)
include inc/*.mk
include
all: ; @echo A=$(A) B=$(B) C=$(C) D=$(D)
