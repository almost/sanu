def plan_route(start, stops):
    route = find_route(
        start,
        stops,
        avoid=["tolls", "ferries"],
        limit=25,
    )
    return route
