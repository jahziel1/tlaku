SELECT blob4 AS os, blob5 AS os_major, blob6 AS arch, blob7 AS idioma, blob8 AS instalador, blob9 AS modo,
       COUNT(DISTINCT blob18) * AVG(double2) AS instalaciones
FROM tlaku_usage
WHERE blob1 = 'session_start' AND timestamp > NOW() - INTERVAL '30' DAY
GROUP BY os, os_major, arch, idioma, instalador, modo
ORDER BY instalaciones DESC
