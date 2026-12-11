include inc1.mk
$(info $(MAKEFILE_LIST))
$(info $(lastword $(MAKEFILE_LIST)))
all: ; @echo $(MAKEFILE_LIST)
inc1.mk: ; @echo 'include inc2.mk' > $@
inc2.mk: ; @echo 'x=1' > $@
