# Count the birds at the feeder.
birds = 0
for visit in visits:
    birds += visit.size  # a flock counts each bird
    # Robins are shy, so wait a little longer.
    wait(5)
# The end of the day.
