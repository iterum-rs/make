$(shell touch dep foo)
all: foo bar
foo bar &: dep
	echo build $@
	touch foo
