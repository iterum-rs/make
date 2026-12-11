all: foo baz
foo bar &: dep
	echo build $@ from $^
	touch foo bar
baz &: foo ; echo baz $@
dep: ; touch dep
