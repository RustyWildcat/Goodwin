-- Rank live players per timer before filtering to the polling speaker.
WITH candidates AS (
    SELECT t.id, t.due, t.deadline, d.id AS device,
           row_number() OVER (PARTITION BY t.id ORDER BY
               (d.room IS p.room) DESC, (d.id=t.origin_device) DESC, d.id) AS preference
    FROM home_timers t
    JOIN devices d ON d.home=t.home
    JOIN inventories i ON i.home=d.home AND i.device=d.id
        AND i.session=d.session AND i.revision=d.revision
    LEFT JOIN timer_presence p ON t.rule='follow' AND p.home=t.home AND p.owner=t.owner
        AND p.observed BETWEEN ?4 AND ?3
    WHERE t.home=?1 AND t.state='scheduled' AND t.due<=?3 AND t.deadline>?3
        AND d.valid_until>?3 AND json_extract(i.snapshot,'$.alarmDelivery')=1
        AND json_extract(i.snapshot,'$.actions[0].available')=1
        AND (d.room=coalesce(t.target_room,t.origin_room) OR d.room=p.room)
        AND NOT EXISTS (SELECT 1 FROM alarm_commands c WHERE c.home=d.home AND c.device=d.id
            AND (c.status='started' OR (c.status IN ('queued','offered') AND c.expires>?3)))
)
SELECT id, deadline FROM candidates WHERE preference=1 AND device=?2
ORDER BY due,id LIMIT 1;
