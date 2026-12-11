$(shell touch -d "2001-01-01 00:00:00" src; touch -d "2002-01-01 00:00:00" mid; touch -d "2003-01-01 00:00:00" out; rm -f top)
all: out top
out: mid ; @echo make out
top: out ; @echo make top
