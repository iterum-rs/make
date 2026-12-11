$(shell touch a.src a.x a.y; touch -d "2 days ago" a.x a.y)
all: a.x a.y
%.x %.y: %.src
	echo build $@
