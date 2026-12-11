$(shell touch a b c x y; touch -d "2 days ago" b)
all: a b c
a b &:: x
	echo one $@ $<
	touch a b
a c &:: y
	echo two $@ $<
	touch a c
