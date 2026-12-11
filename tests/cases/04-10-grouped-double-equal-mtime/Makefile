$(shell touch -d "2026-12-10 10:00" a b c x y; touch -d "2026-12-08 10:00" b)
all: a b c
a b &:: x
	echo one $@ $<
	touch a b
a c &:: y
	echo two $@ $<
	touch a c
