$(shell touch -d "1 day ago" a b c; touch -d "3 days ago" b; touch -d "1 hour ago" x y)
all: a b c
a b &:: x
	echo one $@ $<
	touch a b
a c &:: y
	echo two $@ $<
	touch a c
