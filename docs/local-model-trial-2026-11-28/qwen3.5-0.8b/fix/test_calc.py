from calc import add as c_add
import sys

# First test on Python only (no path)
print("=== Testing calc.py ===")
try:
    assert c_add(2, 3) == 5, "Failed!"
except AssertionError as e:
    print(f"FAIL: {e}")
else:
    print("OK - no exception raised")

# Second test on path (simulating what the original file uses)
print("\n=== Testing calc.py ===\n")
try:
    assert c_add(2, 3) == 5, "Failed!"
except AssertionError as e:
    if sys.argv:
        print(f"Error on Python10: {e}")
    else:
        print("No error - test passed!")
