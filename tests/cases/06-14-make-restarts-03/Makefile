ifeq ($(MAKE_RESTARTS),)
$(info first)
else ifeq ($(MAKE_RESTARTS),1)
$(info second)
endif
-include a.mk
a.mk: ; @echo 'x=1' > a.mk
all: ; @echo done
