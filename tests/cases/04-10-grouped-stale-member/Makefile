$(shell touch dep foo baz; touch -d "2 days ago" bar)
foo bar baz &: dep
	echo build $@ $? $^
	touch foo bar baz
