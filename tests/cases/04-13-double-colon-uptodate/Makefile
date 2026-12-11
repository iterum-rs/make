$(shell touch -d 2000-01-01 a.txt b.txt; touch log)
log:: a.txt
	echo A >> log
log:: b.txt
	echo B >> log
