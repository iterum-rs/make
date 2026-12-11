all: sub
	@echo top V=$(V) flags=[$(MAKEFLAGS)] mflags=[$(MFLAGS)] level=$(MAKELEVEL)
sub:
	$(MAKE) -f Makefile inner
inner:
	touch built.txt
	@echo inner V=$(V) flags=[$(MAKEFLAGS)] level=$(MAKELEVEL) env=[$$MAKEFLAGS] [$$MFLAGS] [$$MAKELEVEL]
