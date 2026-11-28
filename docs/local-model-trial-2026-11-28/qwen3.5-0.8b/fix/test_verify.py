from calc import add as c_add
import sys
C2 = 5

print("=== Testing on Python only ===")
try:
    assert c_add(2, 3) == C2, "Expected value mismatch"
except AssertionError as e:
    print(f"FAIL: {e}")
else:
    print("OK for Python test")

print("\n=== Testing on path (like original file) ===")
try:
    assert c_add(2, 3) == C2, "Expected value mismatch"
except AssertionError as e:
    if sys.argv:
        print(f"Error: {e}")
    else:
        print("OK for path test!")
