$(shell touch -t 200001010000 a.y; touch -t 200101010000 a.o; rm -f a.c)
a.o: a.c
	@echo > a.o
a.c: a.y
	@echo > a.c
.INTERMEDIATE: a.c
