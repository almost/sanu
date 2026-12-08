# Count all the birds at the feeder and the bath.
birds = 0
for visit in visits:
    # A flock counts each bird.
    birds += visit.size
    # Robins are shy, so wait much longer.
    wait(5)  # minutes
