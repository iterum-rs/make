$(shell touch -t 200001010000 a.y; touch -t 200101010000 a.o; rm -f a.c)
%.o: %.c
	@echo > $@
%.c: %.y
	@echo > $@
.SECONDARY: a.c
