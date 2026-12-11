$(shell touch dep foo bar; touch -d "2 days ago" foo bar; touch extra)
foo bar &: dep
	echo build $@ '$^' '$?'
	touch foo bar
bar: extra
extra: ; touch extra
