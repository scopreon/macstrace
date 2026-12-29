# make             build macstrace and the test programs
# make test        trace every test program and check the output
# make trace-fork  trace test/fork.c and show everything

MACSTRACE = target/debug/macstrace
NAMES = $(basename $(notdir $(wildcard test/*.c)))
PROGRAMS = $(NAMES:%=target/test/%)
CFLAGS = -Wall -Wextra -Wno-unused-result

all: macstrace $(PROGRAMS)

macstrace:
	cargo build --quiet
	codesign --sign - --force --entitlements debugger.entitlements $(MACSTRACE)

target/test/%: test/%.c
	@mkdir -p $(@D)
	$(CC) $(CFLAGS) $< -o $@

test: all
	@failed=0; for name in $(NAMES); do \
		test/check.sh $(MACSTRACE) test/$$name.c target/test/$$name || failed=1; \
	done; exit $$failed

trace-%: macstrace target/test/%
	$(MACSTRACE) -f target/test/$*

.PHONY: all macstrace test
