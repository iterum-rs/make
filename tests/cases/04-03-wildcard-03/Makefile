$(shell mkdir -p wd; touch wd/f1)
all: wd/f?
	@echo $^
all: ; @echo $(wildcard wd/f*) $(wildcard nonexist)
