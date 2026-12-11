$(info [$(MAKE_RESTARTS)])
-include a.mk
all: ; @echo "[$(MAKE_RESTARTS)] [$$MAKE_RESTARTS]" ; $(MAKE) -f Makefile sub
sub: ; @echo "sub [$(MAKE_RESTARTS)] [$$MAKE_RESTARTS]"
a.mk: b.mk ; @echo 'x=1' > a.mk
b.mk: ; @echo 'y=1' > b.mk
